use crate::error::ManagerError;
use crate::models::{ClientHealth, LaunchEnvVar, LaunchOptions};
use crate::registry::LaunchProbeStatus;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 表示通过安全校验后的客户端启动目标。
pub struct LaunchTarget {
    /// 客户端可执行文件路径。
    pub executable_path: PathBuf,
    /// 客户端启动工作目录。
    pub working_dir: PathBuf,
    /// 传给客户端的额外参数（含临时配置脚本的 `-f`）。
    pub arguments: Vec<String>,
    /// 传给客户端的额外环境变量。
    pub environment: Vec<LaunchEnvVar>,
}

/// 表示一次受控启动探测的结果。
pub struct LaunchProbeResult {
    /// 启动探测状态。
    pub status: LaunchProbeStatus,
    /// 可直接写入兼容性记录的结果摘要。
    pub message: String,
}

/// 判断进程名是否为 DDNet 客户端可执行文件名。
pub fn is_ddnet_process_name(name: &str) -> bool {
    matches!(name, "DDNet.exe" | "ddnet.exe" | "DDNet" | "ddnet")
}

/// 判断系统中是否存在正在运行的指定客户端可执行文件。
pub fn is_client_running(path: &Path) -> Result<bool, ManagerError> {
    let target = normalize_executable_path(path)?;
    Ok(system_process_matches_path(&target))
}

/// 判断指定安装目录下是否有进程仍在运行（可执行文件位于该目录子树内）。
///
/// 用于安装事务在 rename 前做最后一次占用快照检测，避免 Windows 上 rename
/// 被占用目录导致回滚链双失败。返回 `false` 时不保证 rename 一定成功，仅表示
/// 调用瞬间未观察到占用。
pub fn is_install_dir_busy(install_dir: &Path) -> bool {
    let Ok(canonical_install_dir) = std::fs::canonicalize(install_dir) else {
        return false;
    };
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        let Some(exe) = process.exe() else {
            return false;
        };
        std::fs::canonicalize(exe)
            .is_ok_and(|exe_canonical| exe_canonical.starts_with(&canonical_install_dir))
    })
}

/// 解析并校验客户端启动目标，确保只启动完整客户端目录内的 DDNet 可执行文件。
pub fn resolve_launch_target(path: &Path) -> Result<LaunchTarget, ManagerError> {
    resolve_launch_target_with_options(path, &LaunchOptions::default())
}

/// 解析并校验带高级启动设置的客户端启动目标。
///
/// 参数/工作目录/临时脚本路径均在启动前校验，工作目录与临时脚本的相对路径
/// 按安装目录解析；任何非法配置都拒绝启动而不是静默忽略。
pub fn resolve_launch_target_with_options(
    path: &Path,
    options: &LaunchOptions,
) -> Result<LaunchTarget, ManagerError> {
    if !path.is_file() {
        return Err(ManagerError::Internal(format!(
            "launch target is not a file: {}",
            path.display()
        )));
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            ManagerError::Internal(format!(
                "launch target has invalid file name: {}",
                path.display()
            ))
        })?;

    if !crate::client_catalog::is_known_client_executable_name(file_name) {
        return Err(ManagerError::Internal(format!(
            "launch target is not a supported client executable: {file_name}"
        )));
    }

    let parent = path.parent().ok_or_else(|| {
        ManagerError::Internal(format!(
            "launch target has no parent directory: {}",
            path.display()
        ))
    })?;

    if !parent.is_dir() {
        return Err(ManagerError::Internal(format!(
            "launch target parent is not a directory: {}",
            parent.display()
        )));
    }

    let installation = crate::client_scan::validate_client_dir(parent)?;
    if installation.health != ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "launch target client directory is not healthy: {:?}",
            installation.health
        )));
    }

    let (working_dir, arguments, environment) = resolve_launch_details(parent, options)?;
    Ok(LaunchTarget {
        executable_path: path.to_path_buf(),
        working_dir,
        arguments,
        environment,
    })
}

/// 校验并解析高级启动设置，返回工作目录、最终参数与环境变量。
fn resolve_launch_details(
    install_dir: &Path,
    options: &LaunchOptions,
) -> Result<(PathBuf, Vec<String>, Vec<LaunchEnvVar>), ManagerError> {
    let working_dir = resolve_launch_workdir(install_dir, options)?;
    let arguments = resolve_launch_arguments(install_dir, options)?;
    let environment = resolve_launch_environment(options)?;
    Ok((working_dir, arguments, environment))
}

fn resolve_relative_to(install_dir: &Path, value: &str) -> PathBuf {
    let candidate = Path::new(value);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        install_dir.join(candidate)
    }
}

fn resolve_launch_workdir(
    install_dir: &Path,
    options: &LaunchOptions,
) -> Result<PathBuf, ManagerError> {
    let Some(value) = options
        .working_dir
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(install_dir.to_path_buf());
    };
    let resolved = resolve_relative_to(install_dir, value);
    if !resolved.is_dir() {
        return Err(ManagerError::Internal(format!(
            "launch working directory does not exist or is not a directory: {}",
            resolved.display()
        )));
    }
    Ok(resolved)
}

fn resolve_launch_arguments(
    install_dir: &Path,
    options: &LaunchOptions,
) -> Result<Vec<String>, ManagerError> {
    let mut arguments = Vec::with_capacity(options.arguments.len() + 2);
    for argument in &options.arguments {
        if argument.contains('\0') {
            return Err(ManagerError::Internal(
                "launch argument contains NUL byte".to_string(),
            ));
        }
        if argument == "-f" {
            return Err(ManagerError::Internal(
                "launch arguments already contain -f; use session_config_script instead"
                    .to_string(),
            ));
        }
        arguments.push(argument.clone());
    }
    if let Some(script) = options
        .session_config_script
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let resolved = resolve_session_script(install_dir, script)?;
        arguments.push("-f".to_string());
        arguments.push(resolved.to_string_lossy().to_string());
    }
    Ok(arguments)
}

fn resolve_session_script(install_dir: &Path, script: &str) -> Result<PathBuf, ManagerError> {
    let resolved = resolve_relative_to(install_dir, script);
    if !resolved.is_file() {
        return Err(ManagerError::Internal(format!(
            "session config script does not exist: {}",
            resolved.display()
        )));
    }
    let is_cfg = resolved
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cfg"));
    if !is_cfg {
        return Err(ManagerError::Internal(format!(
            "session config script must be a .cfg file: {}",
            resolved.display()
        )));
    }
    Ok(resolved)
}

fn resolve_launch_environment(options: &LaunchOptions) -> Result<Vec<LaunchEnvVar>, ManagerError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut environment = Vec::with_capacity(options.environment.len());
    for item in &options.environment {
        let key = item.key.trim();
        if key.is_empty() || key.contains('=') || key.contains('\0') || item.value.contains('\0') {
            return Err(ManagerError::Internal(format!(
                "invalid launch environment variable: {:?}",
                item.key
            )));
        }
        // Windows 环境变量名大小写不敏感，必须按规范化键判重，避免 PATH 与 Path 同时存在。
        let dedupe_key = if cfg!(windows) {
            key.to_ascii_lowercase()
        } else {
            key.to_string()
        };
        if !seen.insert(dedupe_key) {
            return Err(ManagerError::Internal(format!(
                "duplicate launch environment variable: {key}"
            )));
        }
        environment.push(LaunchEnvVar {
            key: key.to_string(),
            value: item.value.clone(),
        });
    }
    environment.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(environment)
}

/// 构造实际启动命令（供探测、启动与测试复用）。
fn build_launch_command(target: &LaunchTarget) -> std::process::Command {
    let mut command = std::process::Command::new(&target.executable_path);
    command
        .current_dir(&target.working_dir)
        .args(&target.arguments);
    for variable in &target.environment {
        command.env(&variable.key, &variable.value);
    }
    #[cfg(windows)]
    hide_console_window(&mut command);
    command
}

#[cfg(windows)]
fn hide_console_window(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// 启动指定路径的客户端可执行文件。
pub fn launch_executable(path: &str) -> Result<(), ManagerError> {
    let target = resolve_launch_target(Path::new(path))?;

    build_launch_command(&target)
        .spawn()
        .map(|_| ())
        .map_err(|error| ManagerError::Internal(format!("failed to launch {path}: {error}")))
}

/// 启动客户端并在限定时间内观察进程是否出现。
pub fn launch_executable_with_probe(
    path: &str,
    timeout: Duration,
) -> Result<LaunchProbeResult, ManagerError> {
    launch_executable_with_options_and_probe(path, &LaunchOptions::default(), timeout)
}

/// 按高级启动设置启动客户端并观察进程。
pub(crate) fn launch_executable_with_options_and_probe(
    path: &str,
    options: &LaunchOptions,
    timeout: Duration,
) -> Result<LaunchProbeResult, ManagerError> {
    let target = resolve_launch_target_with_options(Path::new(path), options)?;
    let observed_target = normalize_executable_path(&target.executable_path)?;
    spawn_and_probe(&target, &observed_target, timeout)
}

/// 对已通过 `validate_client_dir` 校验的客户端按高级启动设置执行启动探测。
pub(crate) fn launch_prevalidated_with_options_and_probe(
    executable_path: &str,
    options: &LaunchOptions,
    timeout: Duration,
) -> Result<LaunchProbeResult, ManagerError> {
    let executable = Path::new(executable_path);
    let install_dir = executable.parent().ok_or_else(|| {
        ManagerError::Internal(format!(
            "launch target has no parent directory: {}",
            executable.display()
        ))
    })?;
    let (working_dir, arguments, environment) = resolve_launch_details(install_dir, options)?;
    let target = LaunchTarget {
        executable_path: executable.to_path_buf(),
        working_dir,
        arguments,
        environment,
    };
    let observed_target = normalize_executable_path(executable)?;
    spawn_and_probe(&target, &observed_target, timeout)
}

fn spawn_and_probe(
    target: &LaunchTarget,
    observed_target: &Path,
    timeout: Duration,
) -> Result<LaunchProbeResult, ManagerError> {
    let mut child = build_launch_command(target).spawn().map_err(|error| {
        ManagerError::Internal(format!(
            "failed to launch {}: {error}",
            target.executable_path.display()
        ))
    })?;
    let started_at = Instant::now();

    loop {
        if system_process_matches_path(observed_target) {
            return Ok(LaunchProbeResult {
                status: LaunchProbeStatus::Verified,
                message: "受控启动探测已观察到客户端进程".to_string(),
            });
        }

        if let Some(status) = child.try_wait().map_err(|error| {
            ManagerError::Internal(format!("failed to observe launched process: {error}"))
        })? {
            return Ok(LaunchProbeResult {
                status: LaunchProbeStatus::Exited,
                message: format!("客户端启动后提前退出: {status}"),
            });
        }

        if started_at.elapsed() >= timeout {
            return Ok(LaunchProbeResult {
                status: LaunchProbeStatus::Unobserved,
                message: "客户端已启动，但未在限定时间内观察到进程".to_string(),
            });
        }

        std::thread::sleep(Duration::from_millis(100));
    }
}

fn normalize_executable_path(path: &Path) -> Result<PathBuf, ManagerError> {
    if !path.is_file() {
        return Err(ManagerError::Internal(format!(
            "client executable is not a file: {}",
            path.display()
        )));
    }

    std::fs::canonicalize(path).map_err(|error| {
        ManagerError::Internal(format!("failed to canonicalize client executable: {error}"))
    })
}

fn system_process_matches_path(target: &Path) -> bool {
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    system
        .processes()
        .values()
        .filter_map(|process| process.exe())
        .any(|path| process_path_matches(path, target))
}

fn process_path_matches(process_path: &Path, target: &Path) -> bool {
    std::fs::canonicalize(process_path).is_ok_and(|path| path == target)
}

/// 按客户端类型判断是否存在运行中的客户端进程。
pub(crate) fn is_known_client_process_running(client_id: &str) -> bool {
    let names: &[&str] = match client_id {
        "ddnet" => &[
            "ddnet.exe",
            "ddnet",
            "qmclient.exe",
            "qmclient",
            "taterclient.exe",
            "taterclient",
        ],
        "qmclient" => &["ddnet.exe", "ddnet", "qmclient.exe", "qmclient"],
        "teeworlds" => &["teeworlds.exe", "teeworlds"],
        _ => return false,
    };
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        let name = process.name().to_string_lossy().to_ascii_lowercase();
        names.iter().any(|candidate| name == *candidate)
    })
}

/// 判断 QmClient 安装/更新前是否存在需要等待退出的进程。
///
/// 覆盖 DDNet、QmClient、QmClient 自带更新器与 DDNet 服务端，避免与客户端
/// 自带更新器或运行中的客户端并发修改安装目录。
pub(crate) fn is_qmclient_install_blocked() -> bool {
    const NAMES: &[&str] = &[
        "ddnet.exe",
        "ddnet",
        "qmclient.exe",
        "qmclient",
        "qmclient-updater.exe",
        "qmclient-updater",
        "ddnet-server.exe",
        "ddnet-server",
    ];
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        let name = process.name().to_string_lossy().to_ascii_lowercase();
        NAMES.iter().any(|candidate| name == *candidate)
    })
}

/// 判断 Steam 客户端进程是否正在运行。
pub(crate) fn is_steam_process_running() -> bool {
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        let name = process.name().to_string_lossy().to_ascii_lowercase();
        name == "steam.exe" || name == "steam"
    })
}

#[cfg(test)]
#[path = "test/process.rs"]
mod tests;
