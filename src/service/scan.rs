//! 客户端扫描服务：两阶段扫描常见位置与全盘回退，并实时推送进度。

use super::events::{AppEvent, EventBus, ScanPhase, ScanPhaseEvent, ScanProgress};
use super::Backend;
use crate::error::ManagerError;
use crate::models::{ClientHealth, ClientInstallation, ScanClientInstallationsOptions};
use crate::registry::ClientRegistry;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

/// 默认最多收集的候选数。
const DEFAULT_SCAN_MAX_RESULTS: usize = 50;
/// 默认扫描软超时（秒）。
const DEFAULT_SCAN_TIMEOUT_SECS: u64 = 180;

/// 扫描取消状态：保存 master cancellation token。
#[derive(Default)]
pub struct ScanCancelState(pub std::sync::Mutex<Option<CancellationToken>>);

impl ScanCancelState {
    fn set(&self, token: CancellationToken) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = Some(token);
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

/// 把 ntfs-search 的进度事件转发到事件总线。
struct EventScanSink {
    events: EventBus,
}

impl ntfs_search::ProgressSink for EventScanSink {
    fn emit(&self, event: ntfs_search::ProgressEvent) {
        self.events
            .emit(AppEvent::ScanProgress(ScanProgress::Backend(event)));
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

    /// 扫描本机 DDNet 兼容客户端。
    ///
    /// 未指定 roots 时先扫 Steam / Program Files / 用户目录，未达上限再回退全盘。
    pub async fn scan_clients(
        &self,
        options: Option<ScanClientInstallationsOptions>,
    ) -> Result<Vec<ClientInstallation>, ManagerError> {
        let options = options.unwrap_or_default();
        let settings = self.registry.load_app_settings()?;
        let excluded: Vec<PathBuf> = settings
            .scan_excluded_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        let max_results = settings
            .scan_max_results
            .unwrap_or(DEFAULT_SCAN_MAX_RESULTS);
        let total_timeout = settings
            .scan_timeout_secs
            .unwrap_or(DEFAULT_SCAN_TIMEOUT_SECS);
        let master_cancel = CancellationToken::new();
        self.scan_cancel.set(master_cancel.clone());
        emit_scan_phase(&self.events, ScanPhase::Started);
        let priority_roots = if options.roots.is_empty() {
            tokio::task::spawn_blocking(collect_priority_roots)
                .await
                .map_err(|error| ManagerError::Internal(format!("priority_roots join: {error}")))?
        } else {
            Vec::new()
        };
        let context = TwoPhaseScanContext {
            backend: self,
            options: &options,
            excluded: &excluded,
            max_results,
            total_timeout,
            priority_roots,
            master_cancel,
        };
        let result = run_two_phase_scan(context).await;
        self.scan_cancel.clear();
        result
    }
}

/// 两阶段扫描上下文。
struct TwoPhaseScanContext<'a> {
    backend: &'a Backend,
    options: &'a ScanClientInstallationsOptions,
    excluded: &'a [PathBuf],
    max_results: usize,
    total_timeout: u64,
    priority_roots: Vec<PathBuf>,
    master_cancel: CancellationToken,
}

/// 单次扫描参数。
struct ScanConfig {
    roots: Vec<PathBuf>,
    excluded: Vec<PathBuf>,
    max_results: usize,
    timeout_secs: u64,
    include_unhealthy: bool,
    phase: ScanPhase,
}

/// 先扫 priority，不足上限再扫 fallback。
async fn run_two_phase_scan(
    context: TwoPhaseScanContext<'_>,
) -> Result<Vec<ClientInstallation>, ManagerError> {
    let registry = &context.backend.registry;
    let events = context.backend.events.clone();
    let mut all: Vec<ClientInstallation> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    if !context.priority_roots.is_empty() {
        let found = run_scan(
            ScanConfig {
                roots: context.priority_roots.clone(),
                excluded: context.excluded.to_vec(),
                max_results: context.max_results,
                timeout_secs: context.total_timeout / 3,
                include_unhealthy: context.options.include_unhealthy,
                phase: ScanPhase::Priority,
            },
            registry,
            &events,
            context.master_cancel.clone(),
        )
        .await?;
        for item in found {
            if seen.insert(item.id.clone()) {
                upsert_scan_hit(registry, &item, "priority");
                all.push(item);
            }
        }
        if all.len() >= context.max_results {
            return Ok(all);
        }
    }
    let mut roots: Vec<PathBuf> = if context.options.roots.is_empty() {
        collect_default_drive_roots()
    } else {
        context.options.roots.iter().map(PathBuf::from).collect()
    };
    if context.options.include_saved_paths {
        roots.extend(
            registry
                .list_client_installations()?
                .into_iter()
                .filter_map(|c| PathBuf::from(c.install_dir).parent().map(PathBuf::from)),
        );
    }
    let found = run_scan(
        ScanConfig {
            roots,
            excluded: context.excluded.to_vec(),
            max_results: context.max_results,
            timeout_secs: context.total_timeout,
            include_unhealthy: context.options.include_unhealthy,
            phase: ScanPhase::Fallback,
        },
        registry,
        &events,
        context.master_cancel,
    )
    .await?;
    for item in found {
        if seen.insert(item.id.clone()) {
            upsert_scan_hit(registry, &item, "fallback");
            all.push(item);
        }
    }
    all.sort_by(|a, b| a.install_dir.cmp(&b.install_dir));
    Ok(all)
}

/// 单次扫描：调用 ntfs-search 并把路径转成客户端记录。
async fn run_scan(
    config: ScanConfig,
    registry: &ClientRegistry,
    events: &EventBus,
    cancel: CancellationToken,
) -> Result<Vec<ClientInstallation>, ManagerError> {
    emit_scan_phase(events, config.phase);
    let opts = ntfs_search::NtfsScanOptions::new(|name| {
        ["DDNet.exe", "ddnet.exe"]
            .iter()
            .any(|expected| name.eq_ignore_ascii_case(expected))
    })
    .with_roots(config.roots)
    .with_max_results(config.max_results)
    .with_timeout(std::time::Duration::from_secs(config.timeout_secs));
    let progress = std::sync::Arc::new(EventScanSink {
        events: events.clone(),
    });
    let entries = ntfs_search::find_files(opts, progress, cancel)
        .await
        .map_err(ManagerError::from)?;
    let mut installations = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let Some(parent) = entry.path.parent() else {
            continue;
        };
        if crate::client_scan::is_local_smoke_tmp_path(parent) {
            continue;
        }
        if config.excluded.iter().any(|ex| {
            crate::client_scan::normalize_for_compare(ex)
                == crate::client_scan::normalize_for_compare(parent)
        }) {
            continue;
        }
        let mut installation = crate::client_scan::validate_client_dir(parent)?;
        if !config.include_unhealthy && installation.health != ClientHealth::Ok {
            continue;
        }
        upgrade_identity_with_registry_fingerprint(&mut installation, registry)?;
        if seen.insert(installation.id.clone()) {
            installations.push(installation);
        }
    }
    installations.sort_by(|a, b| a.install_dir.cmp(&b.install_dir));
    Ok(installations)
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

/// 扫描命中落库，保留已有默认客户端标记。
fn upsert_scan_hit(registry: &ClientRegistry, installation: &ClientInstallation, label: &str) {
    if installation.health != ClientHealth::Ok {
        return;
    }
    let keep_default = registry
        .client_installation_by_id(&installation.id)
        .ok()
        .flatten()
        .is_some_and(|existing| existing.is_default);
    let mut to_upsert = installation.clone();
    if keep_default {
        to_upsert.is_default = true;
    }
    if let Err(error) = registry.upsert_client_installation(&to_upsert) {
        eprintln!(
            "[scan] {label} upsert failed for {}: {error}",
            installation.install_dir
        );
    }
}

/// 优先扫描位置：Steam、Program Files、用户目录与各盘 Games。
fn collect_priority_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let push = |roots: &mut Vec<PathBuf>, path: PathBuf| {
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    };
    #[cfg(windows)]
    {
        push(
            &mut roots,
            PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common"),
        );
        push(
            &mut roots,
            PathBuf::from(r"C:\Program Files\Steam\steamapps\common"),
        );
        for letter in b'C'..=b'Z' {
            push(
                &mut roots,
                PathBuf::from(format!("{}:\\Steam\\steamapps\\common", letter as char)),
            );
        }
        for env in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(path) = std::env::var_os(env) {
                push(&mut roots, PathBuf::from(path));
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let user = PathBuf::from(profile);
            for sub in ["Downloads", "Desktop", "Documents", "Games"] {
                push(&mut roots, user.join(sub));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            push(&mut roots, PathBuf::from(local));
        }
        for letter in b'C'..=b'Z' {
            push(
                &mut roots,
                PathBuf::from(format!("{}:\\Games", letter as char)),
            );
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            push(&mut roots, home.join(".steam/steam/steamapps/common"));
            push(&mut roots, home.join(".local/share/Steam/steamapps/common"));
            for sub in ["Games", "Downloads", "Desktop"] {
                push(&mut roots, home.join(sub));
            }
        }
        for path in ["/usr/share", "/usr/local/share", "/opt"] {
            push(&mut roots, PathBuf::from(path));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            push(
                &mut roots,
                home.join("Library/Application Support/Steam/steamapps/common"),
            );
            push(&mut roots, home.join("Applications"));
            push(&mut roots, home.join("Games"));
            push(&mut roots, home.join("Downloads"));
            push(&mut roots, home.join("Desktop"));
        }
        push(&mut roots, PathBuf::from("/Applications"));
    }
    roots
}

/// 默认盘符根目录（C 盘固定，其他盘存在才加入）。
fn collect_default_drive_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("C:\\")];
    #[cfg(windows)]
    {
        for letter in b'D'..=b'Z' {
            let path = PathBuf::from(format!("{}:\\", letter as char));
            if path.exists() {
                roots.push(path);
            }
        }
    }
    #[cfg(not(windows))]
    {
        roots.clear();
        roots.push(PathBuf::from("/"));
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ClientCompatibility, ClientConfidence, ClientInstallSource};

    #[test]
    fn scan_cancel_state_cancel_returns_false_when_empty() {
        let state = ScanCancelState::default();
        assert!(!state.cancel());
    }

    #[test]
    fn scan_cancel_state_cancel_returns_true_after_set() {
        let state = ScanCancelState::default();
        let token = CancellationToken::new();
        state.set(token);
        assert!(state.cancel());
        assert!(!state.cancel());
    }

    #[test]
    fn collect_priority_roots_does_not_panic() {
        let _ = collect_priority_roots();
    }

    fn scan_hit_client(id: &str, health: ClientHealth, is_default: bool) -> ClientInstallation {
        ClientInstallation {
            id: id.to_string(),
            client_id: "qmclient".to_string(),
            display_name: "QmClient".to_string(),
            install_dir: format!("C:/Games/{id}"),
            executable_path: format!("C:/Games/{id}/DDNet.exe"),
            storage_cfg_path: format!("C:/Games/{id}/storage.cfg"),
            data_dir: format!("C:/Games/{id}/data"),
            user_data_dir: None,
            version: None,
            is_default,
            health,
            missing_items: Vec::new(),
            install_source: ClientInstallSource::Manual,
            confidence: ClientConfidence::Compatible,
            manager_owned: false,
            compatibility: ClientCompatibility::default(),
            upstream_url: None,
            pe_company_name: None,
            pe_product_name: None,
            pe_file_version: None,
            exe_sha256: None,
            last_scanned_at: None,
        }
    }

    fn temp_registry() -> (tempfile::TempDir, ClientRegistry) {
        let dir = tempfile::tempdir().expect("临时目录");
        let registry =
            ClientRegistry::open(&dir.path().join("scan-test.sqlite")).expect("注册表应打开成功");
        (dir, registry)
    }

    #[test]
    fn upsert_scan_hit_skips_unhealthy() {
        let (_dir, registry) = temp_registry();
        let broken = scan_hit_client("broken-1", ClientHealth::MissingExecutable, false);
        upsert_scan_hit(&registry, &broken, "priority");
        assert!(registry
            .list_client_installations()
            .expect("读取")
            .is_empty());
    }

    #[test]
    fn upsert_scan_hit_preserves_existing_default() {
        let (_dir, registry) = temp_registry();
        let mut initial = scan_hit_client("preserved-1", ClientHealth::Ok, false);
        registry
            .upsert_client_installation(&initial)
            .expect("初始写入");
        registry
            .set_default_client("preserved-1")
            .expect("设置默认");
        initial.version = Some("1.2.3".to_string());
        upsert_scan_hit(&registry, &initial, "priority");
        let after = registry
            .client_installation_by_id("preserved-1")
            .expect("查询")
            .expect("存在");
        assert!(after.is_default);
        assert_eq!(after.version.as_deref(), Some("1.2.3"));
    }
}
