//! 客户端扫描服务：只扫描常见安装位置与已记录客户端目录，不进行全盘枚举。

use super::events::{AppEvent, EventBus, ScanPhase, ScanPhaseEvent, ScanProgress};
use super::Backend;
use crate::error::ManagerError;
use crate::models::{ClientHealth, ClientInstallation};
use crate::registry::ClientRegistry;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

/// 默认最多收集的候选数。
const DEFAULT_SCAN_MAX_RESULTS: usize = 50;
/// 默认扫描软超时（秒）。
const DEFAULT_SCAN_TIMEOUT_SECS: u64 = 180;
/// 常见目录扫描的最大递归深度（根目录为 0，直接子项为 1）。
const MAX_SCAN_DEPTH: usize = 4;

/// 扫描取消状态：保存 master cancellation token。
#[derive(Default)]
pub struct ScanCancelState(pub std::sync::Mutex<Option<CancellationToken>>);

impl ScanCancelState {
    #[cfg(test)]
    fn set(&self, token: CancellationToken) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = Some(token);
        }
    }

    /// 尝试占用扫描槽位；已有扫描进行中时返回 `false`。
    fn try_set(&self, token: CancellationToken) -> bool {
        match self.0.lock() {
            Ok(mut guard) if guard.is_none() => {
                *guard = Some(token);
                true
            }
            _ => false,
        }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = None;
        }
    }

    /// 取消当前扫描；没有扫描时返回 `false`。
    pub fn cancel(&self) -> bool {
        if let Ok(mut guard) = self.0.lock() {
            if let Some(token) = guard.take() {
                token.cancel();
                return true;
            }
        }
        false
    }
}

/// 发送业务层扫描阶段事件。
fn emit_scan_phase(events: &EventBus, phase: ScanPhase) {
    events.emit(AppEvent::ScanProgress(ScanProgress::Phase(
        ScanPhaseEvent::PhaseStarted { phase },
    )));
}

impl Backend {
    /// 取消当前扫描，返回是否确实有扫描被取消。
    pub fn cancel_scan_clients(&self) -> bool {
        self.scan_cancel.cancel()
    }

    /// 扫描本机常见位置的 DDNet 兼容客户端。
    ///
    /// 只读取 Steam common、各盘 Games、用户 Downloads/Desktop/Documents 以及已登记
    /// 客户端目录，限深递归；不会枚举整盘或其他目录。
    pub async fn scan_clients(&self) -> Result<Vec<ClientInstallation>, ManagerError> {
        let settings = self.registry.load_app_settings()?;
        let excluded: Vec<PathBuf> = settings
            .scan_excluded_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        let max_results = settings
            .scan_max_results
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_SCAN_MAX_RESULTS);
        let timeout_secs = settings
            .scan_timeout_secs
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_SCAN_TIMEOUT_SECS);
        let master_cancel = CancellationToken::new();
        if !self.scan_cancel.try_set(master_cancel.clone()) {
            return Err(ManagerError::Internal(
                "a scan is already in progress".to_string(),
            ));
        }
        emit_scan_phase(&self.events, ScanPhase::Started);
        emit_scan_phase(&self.events, ScanPhase::Scanning);
        let registry = self.registry.clone();
        let events = self.events.clone();
        let result = tokio::task::spawn_blocking(move || {
            run_local_scan(ScanRunRequest {
                registry: &registry,
                events: &events,
                excluded: &excluded,
                max_results,
                timeout_secs,
                cancel: &master_cancel,
            })
        })
        .await;
        self.scan_cancel.clear();
        match result {
            Ok(outcome) => outcome,
            Err(error) => Err(ManagerError::Internal(format!("scan join: {error}"))),
        }
    }
}

/// 单次常见目录扫描的参数。
struct ScanRunRequest<'a> {
    registry: &'a ClientRegistry,
    events: &'a EventBus,
    excluded: &'a [PathBuf],
    max_results: usize,
    timeout_secs: u64,
    cancel: &'a CancellationToken,
}

/// 执行一次常见目录扫描并校验候选目录。
fn run_local_scan(request: ScanRunRequest<'_>) -> Result<Vec<ClientInstallation>, ManagerError> {
    if request.cancel.is_cancelled() {
        return Err(scan_canceled_error());
    }
    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let budget = RootCollectBudget {
        deadline,
        cancel: request.cancel,
    };
    let roots = collect_scan_roots(request.registry, &budget)?;
    if request.cancel.is_cancelled() {
        return Err(scan_canceled_error());
    }
    let mut walker = ScanWalker {
        excluded: request.excluded,
        deadline,
        cancel: request.cancel,
        events: request.events,
        max_results: request.max_results,
        candidates: Vec::new(),
    };
    let mut timed_out = false;
    for root in &roots {
        if request.cancel.is_cancelled() {
            return Err(scan_canceled_error());
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        match walker.walk_root(root) {
            WalkStop::Completed => {}
            WalkStop::LimitReached => break,
            WalkStop::TimedOut => {
                timed_out = true;
                break;
            }
            WalkStop::Canceled => return Err(scan_canceled_error()),
        }
    }
    if timed_out {
        request.events.emit(AppEvent::ScanTimedOut {
            phase: ScanPhase::Scanning,
        });
    }
    validate_candidates(&walker.candidates, request.registry, request.excluded)
}

fn scan_canceled_error() -> ManagerError {
    ManagerError::Internal("scan cancelled by user".to_string())
}

/// 常见目录扫描器状态。
struct ScanWalker<'a> {
    excluded: &'a [PathBuf],
    deadline: Instant,
    cancel: &'a CancellationToken,
    events: &'a EventBus,
    max_results: usize,
    candidates: Vec<PathBuf>,
}

impl ScanWalker<'_> {
    /// 扫描单个根目录，命中 `DDNet.exe`/`ddnet.exe` 时记录其父目录。
    fn walk_root(&mut self, root: &Path) -> WalkStop {
        let root_path = root.to_path_buf();
        if is_excluded_path(root, self.excluded) {
            self.events
                .emit(AppEvent::ScanProgress(ScanProgress::DirectorySkipped {
                    root: root_path,
                    reason: "命中排除路径".to_string(),
                }));
            return WalkStop::Completed;
        }
        self.events
            .emit(AppEvent::ScanProgress(ScanProgress::DirectoryStarted {
                root: root_path.clone(),
            }));
        let mut root_scanned = 0usize;
        let mut stop = WalkStop::Completed;
        let walker = WalkDir::new(root)
            .max_depth(MAX_SCAN_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| !is_excluded_path(entry.path(), self.excluded));
        for entry in walker {
            if self.cancel.is_cancelled() {
                stop = WalkStop::Canceled;
                break;
            }
            if Instant::now() >= self.deadline {
                stop = WalkStop::TimedOut;
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    if let Some(path) = error.path() {
                        self.events
                            .emit(AppEvent::ScanProgress(ScanProgress::DirectorySkipped {
                                root: path.to_path_buf(),
                                reason: error.to_string(),
                            }));
                    }
                    continue;
                }
            };
            root_scanned = root_scanned.saturating_add(1);
            if !entry.file_type().is_file() || !is_ddnet_executable_name(entry.file_name()) {
                continue;
            }
            if let Some(parent) = entry.path().parent() {
                self.candidates.push(parent.to_path_buf());
            }
            self.events
                .emit(AppEvent::ScanProgress(ScanProgress::FoundChanged {
                    found: self.candidates.len(),
                }));
            if self.candidates.len() >= self.max_results {
                stop = WalkStop::LimitReached;
                break;
            }
        }
        self.events
            .emit(AppEvent::ScanProgress(ScanProgress::DirectoryCompleted {
                root: root_path,
                scanned: root_scanned,
                found: self.candidates.len(),
            }));
        stop
    }
}

/// 单根目录扫描的终止原因。
enum WalkStop {
    Completed,
    LimitReached,
    TimedOut,
    Canceled,
}

fn is_ddnet_executable_name(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        ["DDNet.exe", "ddnet.exe"]
            .iter()
            .any(|expected| name.eq_ignore_ascii_case(expected))
    })
}

/// 校验候选目录并返回结构完整的客户端安装记录。
fn validate_candidates(
    candidates: &[PathBuf],
    registry: &ClientRegistry,
    excluded: &[PathBuf],
) -> Result<Vec<ClientInstallation>, ManagerError> {
    let mut installations = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for parent in candidates {
        if crate::client_scan::is_local_smoke_tmp_path(parent) || is_excluded_path(parent, excluded)
        {
            continue;
        }
        let Ok(mut installation) = crate::client_scan::validate_client_dir(parent) else {
            continue;
        };
        if installation.health != ClientHealth::Ok {
            continue;
        }
        if let Err(error) = upgrade_identity_with_registry_fingerprint(&mut installation, registry)
        {
            eprintln!(
                "[scan] fingerprint lookup failed for {}: {error}",
                installation.install_dir
            );
        }
        let merged = upsert_scan_hit(registry, &installation, "common");
        if seen.insert(merged.id.clone()) {
            installations.push(merged);
        }
    }
    installations.sort_by(|a, b| a.install_dir.cmp(&b.install_dir));
    Ok(installations)
}

/// 判断候选目录是否命中排除路径（包含其子目录，Windows 下大小写不敏感）。
fn is_excluded_path(path: &Path, excluded: &[PathBuf]) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let normalized = crate::client_scan::normalize_for_compare(path);
    excluded.iter().any(|item| {
        let excluded_path = crate::client_scan::normalize_for_compare(item);
        if excluded_path.is_empty() {
            return true;
        }
        normalized == excluded_path
            || normalized
                .strip_prefix(&excluded_path)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// 用 registry 指纹库升级扫描识别结果。
fn upgrade_identity_with_registry_fingerprint(
    client: &mut ClientInstallation,
    registry: &ClientRegistry,
) -> Result<(), ManagerError> {
    let Some(hash) = client.exe_sha256.as_ref() else {
        return Ok(());
    };
    let Some(fingerprint) = registry.lookup_fingerprint_by_hash(hash)? else {
        return Ok(());
    };
    client.client_id = fingerprint.client_id;
    client.display_name = fingerprint.display_name;
    if let Some(version) = fingerprint.version {
        client.version = Some(version);
    }
    client.confidence = crate::models::ClientConfidence::Verified;
    if let Some(entry) = crate::client_catalog::catalog_entry_by_id(&client.client_id) {
        client.upstream_url = entry.upstream_url.map(str::to_string);
    }
    Ok(())
}

/// 合并扫描结果与已有记录：保留默认标记、用户自定义名称与启动探测状态。
fn merge_scan_hit(
    existing: Option<&ClientInstallation>,
    installation: &ClientInstallation,
) -> ClientInstallation {
    let mut to_upsert = installation.clone();
    let Some(existing) = existing else {
        return to_upsert;
    };
    to_upsert.is_default = existing.is_default;
    if to_upsert.version.is_none() {
        to_upsert.version = existing.version.clone();
    }
    if existing.manager_owned {
        to_upsert.manager_owned = true;
        to_upsert.install_source = existing.install_source.clone();
    }
    if existing.compatibility.launch_verified {
        to_upsert.compatibility.launch_verified = true;
        to_upsert.compatibility.last_launch_result =
            existing.compatibility.last_launch_result.clone();
        to_upsert.compatibility.status = crate::models::CompatibilityStatus::Verified;
    }
    if let Some(custom_name) = existing.custom_name.clone() {
        to_upsert.display_name = custom_name.clone();
        to_upsert.custom_name = Some(custom_name);
    }
    to_upsert
}

/// 扫描命中落库，保留已有默认标记、自定义名称与启动探测状态。
fn upsert_scan_hit(
    registry: &ClientRegistry,
    installation: &ClientInstallation,
    label: &str,
) -> ClientInstallation {
    if installation.health != ClientHealth::Ok {
        return installation.clone();
    }
    let existing = registry
        .client_installation_by_id(&installation.id)
        .ok()
        .flatten();
    let to_upsert = merge_scan_hit(existing.as_ref(), installation);
    if let Err(error) = registry.upsert_client_installation(&to_upsert) {
        eprintln!(
            "[scan] {label} upsert failed for {}: {error}",
            installation.install_dir
        );
    }
    to_upsert
}

/// 扫描根收集的预算：共享总超时与取消令牌，避免注册表遍历脱离门限。
struct RootCollectBudget<'a> {
    deadline: Instant,
    cancel: &'a CancellationToken,
}

impl RootCollectBudget<'_> {
    fn expired(&self) -> bool {
        self.cancel.is_cancelled() || Instant::now() >= self.deadline
    }
}

/// 扫描根目录：常见安装位置 + 注册表已保存的客户端目录。
fn collect_scan_roots(
    registry: &ClientRegistry,
    budget: &RootCollectBudget<'_>,
) -> Result<Vec<PathBuf>, ManagerError> {
    let mut roots = collect_common_roots();
    #[cfg(windows)]
    for path in collect_registry_roots(budget) {
        push_existing_dir(&mut roots, path);
    }
    for client in registry.list_client_installations()? {
        push_existing_dir(&mut roots, PathBuf::from(client.install_dir));
    }
    Ok(roots)
}

/// 收集常见安装位置（只读目录存在性，不递归磁盘）。
fn collect_common_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        for letter in b'C'..=b'Z' {
            let drive = letter as char;
            for suffix in [
                "\\Steam\\steamapps\\common",
                "\\Program Files (x86)\\Steam\\steamapps\\common",
                "\\Program Files\\Steam\\steamapps\\common",
                "\\Games",
                "\\QmClient",
                "\\DDNet",
                "\\Program Files\\QmClient",
                "\\Program Files (x86)\\QmClient",
                "\\Program Files\\DDNet",
                "\\Program Files (x86)\\DDNet",
            ] {
                push_existing_dir(&mut roots, PathBuf::from(format!("{drive}:{suffix}")));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let programs = PathBuf::from(local).join("Programs");
            for name in ["QmClient", "DDNet"] {
                push_existing_dir(&mut roots, programs.join(name));
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let user = PathBuf::from(profile);
            for sub in ["Downloads", "Desktop", "Documents", "Games"] {
                push_existing_dir(&mut roots, user.join(sub));
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            push_existing_dir(&mut roots, home.join(".steam/steam/steamapps/common"));
            push_existing_dir(&mut roots, home.join(".local/share/Steam/steamapps/common"));
            for sub in ["Games", "Downloads", "Desktop"] {
                push_existing_dir(&mut roots, home.join(sub));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            push_existing_dir(
                &mut roots,
                home.join("Library/Application Support/Steam/steamapps/common"),
            );
            for sub in ["Applications", "Games", "Downloads", "Desktop"] {
                push_existing_dir(&mut roots, home.join(sub));
            }
        }
        push_existing_dir(&mut roots, PathBuf::from("/Applications"));
    }
    roots
}

/// 目录存在且未加入时追加到扫描根列表（按归一化路径去重）。
fn push_existing_dir(roots: &mut Vec<PathBuf>, path: PathBuf) {
    if !path.is_dir() {
        return;
    }
    let normalized = crate::client_scan::normalize_for_compare(&path);
    let duplicate = roots
        .iter()
        .any(|root| crate::client_scan::normalize_for_compare(root) == normalized);
    if !duplicate {
        roots.push(path);
    }
}

/// 从 Windows 卸载信息和 QmClient 软件注册表收集已安装目录。
///
/// 只读取明确带有 QmClient / DDNet 线索的条目，并只返回当前存在的目录；
/// 注册表读取失败时静默跳过，不影响普通扫描。
#[cfg(windows)]
fn collect_registry_roots(budget: &RootCollectBudget<'_>) -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let mut roots = Vec::new();
    let uninstall_paths = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    for (hive, path) in uninstall_paths {
        if budget.expired() {
            break;
        }
        let key = RegKey::predef(hive);
        if let Ok(uninstall) = key.open_subkey(path) {
            collect_uninstall_roots(&uninstall, &mut roots, budget);
        }
    }
    for (hive, path) in [
        (HKEY_CURRENT_USER, "SOFTWARE\\QmClient"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\QmClient"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\QmClient"),
    ] {
        if budget.expired() {
            break;
        }
        let key = RegKey::predef(hive);
        if let Ok(software) = key.open_subkey(path) {
            collect_qmclient_registry_paths(&software, 0, &mut roots, budget);
        }
    }
    roots
}

/// 遍历卸载注册表项，提取匹配客户端的 InstallLocation/DisplayIcon/UninstallString。
#[cfg(windows)]
fn collect_uninstall_roots(
    uninstall: &winreg::RegKey,
    roots: &mut Vec<PathBuf>,
    budget: &RootCollectBudget<'_>,
) {
    const PATH_VALUES: [&str; 4] = [
        "InstallLocation",
        "Inno Setup: App Path",
        "DisplayIcon",
        "UninstallString",
    ];
    for name in uninstall.enum_keys().flatten() {
        if budget.expired() {
            break;
        }
        let Ok(entry) = uninstall.open_subkey(&name) else {
            continue;
        };
        let hints: Vec<String> = ["DisplayName", "Publisher"]
            .into_iter()
            .filter_map(|value_name| read_registry_string(&entry, value_name))
            .collect();
        let path_values: Vec<String> = PATH_VALUES
            .into_iter()
            .filter_map(|value_name| read_registry_string(&entry, value_name))
            .collect();
        let hinted = hints
            .iter()
            .chain(path_values.iter())
            .any(|value| is_client_registry_hint(value));
        if !hinted {
            continue;
        }
        for value in path_values {
            if let Some(dir) = registry_path_to_dir(&value) {
                push_existing_dir(roots, dir);
            }
        }
    }
}

/// 读取 QmClient 软件注册表下的安装路径类字符串值。
#[cfg(windows)]
fn collect_qmclient_registry_paths(
    key: &winreg::RegKey,
    depth: usize,
    roots: &mut Vec<PathBuf>,
    budget: &RootCollectBudget<'_>,
) {
    if budget.expired() {
        return;
    }
    for name in key.enum_values().flatten().map(|(name, _)| name) {
        if budget.expired() {
            break;
        }
        if !is_install_path_value_name(&name) {
            continue;
        }
        let Some(raw) = read_registry_string(key, &name) else {
            continue;
        };
        if let Some(dir) = registry_path_to_dir(&raw) {
            push_existing_dir(roots, dir);
        }
    }
    if depth >= 2 {
        return;
    }
    for name in key.enum_keys().flatten() {
        if budget.expired() {
            break;
        }
        if let Ok(subkey) = key.open_subkey(&name) {
            collect_qmclient_registry_paths(&subkey, depth + 1, roots, budget);
        }
    }
}

#[cfg(windows)]
fn is_install_path_value_name(name: &str) -> bool {
    let normalized: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    matches!(
        normalized.as_str(),
        "installpath" | "installdir" | "installlocation" | "installfolder" | "path" | "dir"
    )
}

#[cfg(windows)]
fn read_registry_string(key: &winreg::RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name).ok().and_then(|value| {
        let expanded = expand_env_placeholders(value.trim());
        (!expanded.trim().is_empty()).then_some(expanded)
    })
}

#[cfg(windows)]
fn expand_env_placeholders(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push('%');
            rest = after;
            continue;
        };
        let name = &after[..end];
        match std::env::var(name) {
            Ok(expanded) => out.push_str(&expanded),
            Err(_) => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(windows)]
fn is_client_registry_hint(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("qmclient") || lower.contains("qm client") || lower.contains("ddnet")
}

/// 从注册表字符串值中提取存在的安全目录：支持引号、图标索引和命令参数。
#[cfg(windows)]
fn registry_path_to_dir(raw: &str) -> Option<PathBuf> {
    let path = PathBuf::from(registry_path_text(raw));
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        if is_wrapper_executable(name) {
            return None;
        }
    }
    let dir = if path.is_dir() {
        path
    } else if path.is_file() {
        path.parent()?.to_path_buf()
    } else {
        return None;
    };
    is_safe_scan_root(&dir).then_some(dir)
}

#[cfg(windows)]
fn is_wrapper_executable(name: &str) -> bool {
    [
        "msiexec.exe",
        "rundll32.exe",
        "regsvr32.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "wscript.exe",
        "cscript.exe",
    ]
    .iter()
    .any(|wrapper| name.eq_ignore_ascii_case(wrapper))
}

#[cfg(windows)]
fn is_safe_scan_root(path: &Path) -> bool {
    if path.parent().is_none() {
        return false;
    }
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.contains("/windows/") || normalized.ends_with("/windows") {
        return false;
    }
    let blocked = ["/program files", "/program files (x86)", "/users"];
    !blocked.iter().any(|suffix| normalized.ends_with(suffix))
}

#[cfg(windows)]
fn registry_path_text(raw: &str) -> &str {
    let trimmed = raw.trim();
    let unquoted = match trimmed.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => trimmed,
    };
    let without_icon = strip_icon_index(unquoted);
    find_executable_boundary(without_icon).unwrap_or(without_icon)
}

#[cfg(windows)]
fn strip_icon_index(value: &str) -> &str {
    let trimmed = value.trim_end();
    let Some((path, index)) = trimmed.rsplit_once(',') else {
        return trimmed;
    };
    let index = index.trim();
    let digits = index.strip_prefix('-').unwrap_or(index);
    if !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit()) {
        path.trim_end()
    } else {
        trimmed
    }
}

#[cfg(windows)]
fn find_executable_boundary(value: &str) -> Option<&str> {
    let lower = value.to_ascii_lowercase();
    let mut earliest: Option<usize> = None;
    for suffix in [".exe", ".ico", ".dll"] {
        let mut search_from = 0;
        while let Some(offset) = lower[search_from..].find(suffix) {
            let end = search_from + offset + suffix.len();
            let boundary_follows = lower[end..]
                .chars()
                .next()
                .is_none_or(|ch| ch.is_whitespace() || ch == ',');
            if boundary_follows {
                earliest = Some(earliest.map_or(end, |current| current.min(end)));
                break;
            }
            search_from = end;
        }
    }
    earliest.map(|end| &value[..end])
}

#[cfg(test)]
#[path = "../test/service_scan.rs"]
mod tests;
