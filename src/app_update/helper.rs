//! 启动器自更新 apply helper：参数解析、等待父进程退出、安装版/便携版落盘。

use super::portable::apply_portable_update;
#[cfg(windows)]
use super::CREATE_NO_WINDOW;
use super::{
    current_utc_rfc3339, update_state_path, AppUpdatePhase, LauncherAssetKind, UpdateTransaction,
    HELPER_APPLY_FLAG, HELPER_LOG_FILE_NAME, PARENT_EXIT_POLL, PARENT_EXIT_TIMEOUT,
    UPDATE_STATE_FILE_NAME,
};
use crate::error::ManagerError;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// helper 请求参数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperRequest {
    pub parent_pid: u32,
    pub kind: LauncherAssetKind,
    pub asset: PathBuf,
    pub install_dir: PathBuf,
    pub restart_exe: PathBuf,
    /// 期望的安装包 SHA-256；由启动器下载校验后写入，helper 应用前再次校验。
    pub expected_sha256: Option<String>,
    /// 可选更新状态文件路径；helper 复制到临时目录后仍能更新原数据目录状态。
    pub state_file: Option<PathBuf>,
}

/// 构造传递给 `--apply-update` helper 的参数列表。
pub fn build_helper_args(request: &HelperRequest) -> Vec<String> {
    let mut args = vec![
        HELPER_APPLY_FLAG.to_string(),
        "--parent-pid".to_string(),
        request.parent_pid.to_string(),
        "--kind".to_string(),
        match request.kind {
            LauncherAssetKind::SetupExe => "setup".to_string(),
            LauncherAssetKind::PortableZip => "portable".to_string(),
        },
        "--asset".to_string(),
        request.asset.to_string_lossy().to_string(),
        "--install-dir".to_string(),
        request.install_dir.to_string_lossy().to_string(),
        "--restart-exe".to_string(),
        request.restart_exe.to_string_lossy().to_string(),
    ];
    if let Some(hash) = &request.expected_sha256 {
        args.push("--sha256".to_string());
        args.push(hash.clone());
    }
    if let Some(state_file) = &request.state_file {
        args.push("--state-file".to_string());
        args.push(state_file.to_string_lossy().to_string());
    }
    args
}

/// 解析 helper 参数；没有 `--apply-update` 时返回 `Ok(None)`。
pub fn parse_helper_args(args: &[String]) -> Result<Option<HelperRequest>, ManagerError> {
    if !args.iter().any(|arg| arg == HELPER_APPLY_FLAG) {
        return Ok(None);
    }
    let mut parsed = ParsedHelperArgs::default();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == HELPER_APPLY_FLAG {
            index += 1;
            continue;
        }
        let (flag, inline_value) = split_helper_flag(arg);
        let value = match inline_value {
            Some(value) => value,
            None => {
                index += 1;
                args.get(index)
                    .cloned()
                    .ok_or_else(|| ManagerError::Internal(format!("missing value for {flag}")))?
            }
        };
        parsed.apply(flag, value)?;
        index += 1;
    }
    Ok(Some(parsed.into_request()?))
}

fn split_helper_flag(arg: &str) -> (&str, Option<String>) {
    match arg.split_once('=') {
        Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
        _ => (arg, None),
    }
}

#[derive(Default)]
struct ParsedHelperArgs {
    parent_pid: Option<u32>,
    kind: Option<LauncherAssetKind>,
    asset: Option<PathBuf>,
    install_dir: Option<PathBuf>,
    restart_exe: Option<PathBuf>,
    expected_sha256: Option<String>,
    state_file: Option<PathBuf>,
}

impl ParsedHelperArgs {
    fn apply(&mut self, flag: &str, value: String) -> Result<(), ManagerError> {
        match flag {
            "--parent-pid" => self.set_parent_pid(value),
            "--kind" => self.set_kind(value),
            "--asset" => set_unique_path(&mut self.asset, "--asset", value),
            "--install-dir" => set_unique_path(&mut self.install_dir, "--install-dir", value),
            "--restart-exe" => set_unique_path(&mut self.restart_exe, "--restart-exe", value),
            "--sha256" => set_unique_sha256(&mut self.expected_sha256, value),
            "--state-file" => set_unique_path(&mut self.state_file, "--state-file", value),
            other => Err(ManagerError::Internal(format!(
                "unknown update helper argument: {other}"
            ))),
        }
    }

    fn set_parent_pid(&mut self, value: String) -> Result<(), ManagerError> {
        if self.parent_pid.is_some() {
            return Err(ManagerError::Internal("duplicate --parent-pid".to_string()));
        }
        let pid = value
            .parse::<u32>()
            .map_err(|_| ManagerError::Internal(format!("invalid --parent-pid value: {value}")))?;
        if pid == 0 {
            return Err(ManagerError::Internal(
                "--parent-pid must be greater than 0".to_string(),
            ));
        }
        self.parent_pid = Some(pid);
        Ok(())
    }

    fn set_kind(&mut self, value: String) -> Result<(), ManagerError> {
        if self.kind.is_some() {
            return Err(ManagerError::Internal("duplicate --kind".to_string()));
        }
        self.kind = Some(match value.as_str() {
            "setup" => LauncherAssetKind::SetupExe,
            "portable" => LauncherAssetKind::PortableZip,
            other => {
                return Err(ManagerError::Internal(format!(
                    "invalid --kind value: {other}"
                )));
            }
        });
        Ok(())
    }

    fn into_request(self) -> Result<HelperRequest, ManagerError> {
        let parent_pid = self
            .parent_pid
            .ok_or_else(|| ManagerError::Internal("missing --parent-pid".to_string()))?;
        let kind = self
            .kind
            .ok_or_else(|| ManagerError::Internal("missing --kind".to_string()))?;
        let asset = self
            .asset
            .ok_or_else(|| ManagerError::Internal("missing --asset".to_string()))?;
        let install_dir = self
            .install_dir
            .ok_or_else(|| ManagerError::Internal("missing --install-dir".to_string()))?;
        let restart_exe = self
            .restart_exe
            .ok_or_else(|| ManagerError::Internal("missing --restart-exe".to_string()))?;
        let expected_sha256 = self
            .expected_sha256
            .ok_or_else(|| ManagerError::Internal("missing --sha256".to_string()))?;
        validate_helper_path("--asset", &asset)?;
        validate_helper_path("--install-dir", &install_dir)?;
        validate_helper_path("--restart-exe", &restart_exe)?;
        if let Some(state_file) = &self.state_file {
            validate_helper_path("--state-file", state_file)?;
        }
        Ok(HelperRequest {
            parent_pid,
            kind,
            asset,
            install_dir,
            restart_exe,
            expected_sha256: Some(expected_sha256),
            state_file: self.state_file,
        })
    }
}

fn set_unique_sha256(slot: &mut Option<String>, value: String) -> Result<(), ManagerError> {
    if slot.is_some() {
        return Err(ManagerError::Internal("duplicate --sha256".to_string()));
    }
    let trimmed = value.trim().to_ascii_lowercase();
    if trimmed.len() != 64 || !trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ManagerError::Internal(format!(
            "invalid --sha256 value: {value}"
        )));
    }
    *slot = Some(trimmed);
    Ok(())
}

fn set_unique_path(
    slot: &mut Option<PathBuf>,
    flag: &str,
    value: String,
) -> Result<(), ManagerError> {
    if slot.is_some() {
        return Err(ManagerError::Internal(format!("duplicate {flag}")));
    }
    *slot = Some(PathBuf::from(value));
    Ok(())
}

fn resolve_state_path(request: &HelperRequest) -> PathBuf {
    if let Some(path) = &request.state_file {
        return path.clone();
    }
    if request.install_dir.join(".portable").is_file() {
        request
            .install_dir
            .join("data")
            .join(UPDATE_STATE_FILE_NAME)
    } else {
        update_state_path()
    }
}

fn validate_helper_path(flag: &str, path: &Path) -> Result<(), ManagerError> {
    if path.as_os_str().is_empty() {
        return Err(ManagerError::Internal(format!("{flag} must not be empty")));
    }
    if !path.is_absolute() {
        return Err(ManagerError::Internal(format!(
            "{flag} must be an absolute path: {}",
            path.display()
        )));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(ManagerError::Internal(format!(
            "{flag} contains an unsafe path segment: {}",
            path.display()
        )));
    }
    Ok(())
}

/// 若当前进程由启动器以 `--apply-update` 拉起则执行 helper 并返回 `true`。
///
/// 返回 `false` 时调用方继续正常启动界面。
pub fn run_helper_if_requested() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|arg| arg == HELPER_APPLY_FLAG) {
        return false;
    }
    match parse_helper_args(&args) {
        Ok(Some(request)) => {
            let state_path = resolve_state_path(&request);
            match execute_helper(&request) {
                Ok(()) => {
                    if let Ok(mut transaction) = UpdateTransaction::load_or_new(&state_path) {
                        if transaction.state().phase == AppUpdatePhase::RestartPending {
                            let _ = transaction.mark_completed();
                        }
                    }
                }
                Err(error) => {
                    let message = format!("update helper failed: {error}");
                    eprintln!("{message}");
                    let _ = write_helper_error_log(&request, &message);
                    if let Ok(mut transaction) = UpdateTransaction::load_or_new(&state_path) {
                        if matches!(
                            transaction.state().phase,
                            AppUpdatePhase::Applying | AppUpdatePhase::RestartPending
                        ) {
                            let _ = transaction.fail(message.clone());
                        }
                    }
                }
            }
        }
        Ok(None) => {}
        Err(error) => {
            eprintln!("invalid update helper arguments: {error}");
        }
    }
    true
}

fn execute_helper(request: &HelperRequest) -> Result<(), ManagerError> {
    wait_for_parent_exit(request.parent_pid, PARENT_EXIT_TIMEOUT)?;
    let expected = request
        .expected_sha256
        .as_deref()
        .ok_or_else(|| ManagerError::Internal("missing expected sha256 for update".to_string()))?;
    let actual = crate::download::compute_file_sha256_hex(&request.asset).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to hash update asset {}: {error}",
            request.asset.display()
        ))
    })?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(ManagerError::Internal(format!(
            "update asset sha256 mismatch: expected {expected}, got {actual}"
        )));
    }
    #[cfg(windows)]
    {
        if request.kind == LauncherAssetKind::SetupExe {
            super::verify_update_asset_signature(&request.asset)?;
        }
    }
    match request.kind {
        LauncherAssetKind::SetupExe => {
            #[cfg(windows)]
            {
                apply_setup_update(request)
            }
            #[cfg(not(windows))]
            {
                Err(ManagerError::Internal(
                    "launcher installer self-update is only supported on Windows".to_string(),
                ))
            }
        }
        LauncherAssetKind::PortableZip => apply_portable_update(request),
    }
}

fn wait_for_parent_exit(parent_pid: u32, timeout: Duration) -> Result<(), ManagerError> {
    let deadline = Instant::now() + timeout;
    loop {
        let Ok(mut system) = sysinfo::System::new() else {
            return Err(ManagerError::Internal(
                "failed to create system process snapshot".to_string(),
            ));
        };
        system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let running = system.process(sysinfo::Pid::from_u32(parent_pid)).is_some();
        if !running {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(ManagerError::Internal(format!(
                "parent process {parent_pid} did not exit within {}s; aborting update apply",
                timeout.as_secs()
            )));
        }
        std::thread::sleep(PARENT_EXIT_POLL);
    }
}

#[cfg(windows)]
fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
fn apply_setup_update(request: &HelperRequest) -> Result<(), ManagerError> {
    if !request.asset.is_file() {
        return Err(ManagerError::Internal(format!(
            "setup asset not found: {}",
            request.asset.display()
        )));
    }
    let machine_scope = is_machine_install_dir(&request.install_dir);
    let needs_elevation = machine_scope || !install_dir_writable(&request.install_dir);
    let args = super::build_setup_args_for_scope(&request.install_dir, machine_scope);
    let code = if needs_elevation {
        run_elevated_setup(&request.asset, &args, &request.install_dir)?
    } else {
        run_setup_process(&request.asset, &args)?
    };
    if code != 0 && code != 3010 {
        return Err(ManagerError::Internal(format!(
            "setup installer exited with code {code}"
        )));
    }
    launch_restart_exe(&request.restart_exe, &request.install_dir)
}

#[cfg(windows)]
fn run_setup_process(asset: &Path, args: &[String]) -> Result<i32, ManagerError> {
    let mut command = Command::new(asset);
    command.args(args);
    hide_console_window(&mut command);
    let status = command.status().map_err(|error| {
        ManagerError::Internal(format!(
            "failed to launch setup {}: {error}",
            asset.display()
        ))
    })?;
    Ok(status.code().unwrap_or(-1))
}

/// 判断安装目录是否位于系统级 Program Files 范围（需要沿用每机器 `/ALLUSERS`）。
#[cfg(windows)]
fn is_machine_install_dir(install_dir: &Path) -> bool {
    let normalized = normalize_windows_path(install_dir);
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .map(|path| normalize_windows_path(&path))
        .any(|root| {
            !root.is_empty()
                && (normalized == root
                    || normalized.starts_with(&format!("{root}\\").to_ascii_lowercase()))
        })
}

#[cfg(windows)]
fn normalize_windows_path(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

#[cfg(windows)]
fn install_dir_writable(install_dir: &Path) -> bool {
    let probe_dir = if install_dir.is_dir() {
        install_dir.to_path_buf()
    } else {
        install_dir.parent().unwrap_or(install_dir).to_path_buf()
    };
    if !probe_dir.is_dir() {
        return false;
    }
    let probe = probe_dir.join(format!(".ddnet-launcher-write-test-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 通过 UAC `runas` 提权执行 Setup 并等待退出码。
#[cfg(windows)]
fn run_elevated_setup(
    asset: &Path,
    args: &[String],
    install_dir: &Path,
) -> Result<i32, ManagerError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }
    fn quote_arg(value: &str) -> String {
        if let Some(path) = value.strip_prefix("/DIR=") {
            if path.contains([' ', '\t', '"']) {
                return format!("/DIR=\"{}\"", path.replace('"', ""));
            }
        }
        if value.is_empty() || value.contains([' ', '\t', '"']) {
            format!("\"{}\"", value.replace('"', "\\\""))
        } else {
            value.to_string()
        }
    }

    let file = wide(asset.as_os_str());
    let params_text = args
        .iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let params = wide(std::ffi::OsStr::new(&params_text));
    let directory = wide(install_dir.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: windows::core::w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` 为栈上完整初始化的 SHELLEXECUTEINFOW，字符串指针均指向本函数内
    // 以 NUL 结尾的 UTF-16 缓冲区，调用期间保持存活。
    unsafe {
        ShellExecuteExW(&mut info).map_err(|error| {
            ManagerError::Internal(format!(
                "failed to request elevation for setup {}: {error}",
                asset.display()
            ))
        })?;
    }
    if info.hProcess.is_invalid() {
        return Err(ManagerError::Internal(
            "elevated setup process handle is invalid".to_string(),
        ));
    }
    // SAFETY: `hProcess` 由 ShellExecuteExW 返回且带 NOCLOSEPROCESS，调用等待/查询后关闭。
    let wait_result = unsafe { WaitForSingleObject(info.hProcess, INFINITE) };
    let mut code: u32 = 0;
    // SAFETY: 同上，句柄仍有效；退出码指针指向栈上 u32。
    let exit_result = unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
    // SAFETY: 关闭由 ShellExecuteExW 返回的进程句柄，只关闭一次。
    let _ = unsafe { CloseHandle(info.hProcess) };
    if wait_result != windows::Win32::Foundation::WAIT_OBJECT_0 {
        return Err(ManagerError::Internal(format!(
            "elevated setup wait failed: {wait_result:?}"
        )));
    }
    exit_result.map_err(|error| {
        ManagerError::Internal(format!("failed to query elevated setup exit code: {error}"))
    })?;
    Ok(code as i32)
}

pub(super) fn launch_restart_exe(
    restart_exe: &Path,
    install_dir: &Path,
) -> Result<(), ManagerError> {
    let mut command = Command::new(restart_exe);
    command.current_dir(install_dir);
    #[cfg(windows)]
    hide_console_window(&mut command);
    command.spawn().map(|_| ()).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to restart launcher {}: {error}",
            restart_exe.display()
        ))
    })
}

fn write_helper_error_log(request: &HelperRequest, message: &str) -> Result<(), ManagerError> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = request.state_file.as_deref().and_then(Path::parent) {
        candidates.push(parent.join(HELPER_LOG_FILE_NAME));
    }
    candidates.push(crate::paths::data_root().join(HELPER_LOG_FILE_NAME));
    let log_dir = request
        .install_dir
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(&request.install_dir);
    candidates.push(log_dir.join(HELPER_LOG_FILE_NAME));

    let line = format!("[{}] {message}\n", current_utc_rfc3339());
    let mut last_error: Option<std::io::Error> = None;
    for candidate in candidates {
        let write = (|| -> Result<(), std::io::Error> {
            if let Some(parent) = candidate.parent() {
                fs::create_dir_all(parent)?;
            }
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&candidate)?;
            file.write_all(line.as_bytes())?;
            file.sync_all()
        })();
        match write {
            Ok(()) => return Ok(()),
            Err(error) => last_error = Some(error),
        }
    }
    Err(ManagerError::Internal(format!(
        "failed to write update helper log: {}",
        last_error
            .map(|error| error.to_string())
            .unwrap_or_else(|| "no writable location".to_string())
    )))
}
