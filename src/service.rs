//! 应用服务层：把界面需要的能力收敛为可直接调用的 Rust API。
//!
//! UI 通过 [`Backend`] 调用同步/异步方法，后台任务通过 [`EventBus`] 推送进度事件。

/// 启动器自更新检查、下载、校验与 helper 应用。
mod app_update;
/// 配置方案（账号式配置档案）与自动备份。
pub mod config_profiles;
/// 下载任务管理与安装流程。
pub mod download;
/// 应用事件与进度载荷。
pub mod events;
/// 首次准备 DDNet 的流程服务。
pub mod fresh;
/// 安装事务与回滚。
pub mod install;
/// 已有客户端的实例识别与导入。
mod instances;
/// 游玩时长计时与历史聚合。
mod playtime;
/// QmClient Setup 首次安装流程。
mod qmclient_setup;
/// 客户端扫描服务。
pub mod scan;
mod startup;
/// 游玩统计与诊断信息导出服务。
mod stats;
/// Steam 第三方客户端目录覆盖与备份恢复。
pub mod steam_override;
/// 存储与备份服务。
pub mod storage;
mod system;
mod versions;

use crate::download::DownloadManager;
use crate::error::ManagerError;
use crate::models::{
    AppSettings, CheckClientUpdateRequest, ClientHealth, ClientInstallation, ClientUpdateCheck,
    InstallHistoryRecord, NetworkRouteConfig, UpdateManifest,
};
use crate::registry::ClientRegistry;
use crate::service::events::{AppEvent, EventBus};
use crate::service::fresh::PrepareCancelState;
use crate::service::playtime::{load_temp_session_flags, PlayClientInfo};
use crate::service::scan::ScanCancelState;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

/// 启动器自更新状态与结果类型。
pub use app_update::AppUpdateCheck;
/// 存储与备份概览、备份条目与操作结果类型。
pub use storage::{
    BackupEntry, StorageAnalysis, StorageCategory, StorageCategoryKind, StorageItem,
    StorageOutcome, StorageOverview,
};
/// 桌面快捷方式创建、目录选择、磁盘探测与相关请求类型。
pub use system::{
    create_shortcuts, pick_directory, pick_directory_with_title, pick_file_with_title, probe_disk,
    CreateShortcutsRequest, DiskProbe,
};

/// 启动器运行时信息。
#[derive(Debug, Clone, serde::Serialize)]
pub struct StartupInfo {
    /// 启动器版本。
    pub version: String,
    /// 数据目录。
    pub data_dir: String,
    /// 缓存目录。
    pub cache_dir: String,
    /// 是否便携模式。
    pub portable: bool,
}

/// 启动探测超时（秒）。
const LAUNCH_PROBE_TIMEOUT_SECS: u64 = 2;

/// 启动器后端状态。可在后台任务间克隆共享。
#[derive(Clone)]
pub struct Backend {
    pub(crate) registry: ClientRegistry,
    pub(crate) manager: DownloadManager,
    pub(crate) download_starts: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) download_start_notify: Arc<tokio::sync::Notify>,
    pub(crate) scan_cancel: Arc<ScanCancelState>,
    pub(crate) prepare_cancel: Arc<PrepareCancelState>,
    /// 官方历史版本安装进行中标记，防止并发覆盖下载临时目录与取消状态。
    pub(crate) official_install_busy: Arc<std::sync::atomic::AtomicBool>,
    /// 存储恢复/清理等维护操作进行中标记，阻止并发写入被恢复的数据。
    pub(crate) storage_maintenance: Arc<std::sync::atomic::AtomicBool>,
    /// 本次启动使用临时配置脚本的安装记录 ID；退出后跳过活动方案回写。
    pub(crate) temp_session_installations: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// 序列化临时会话标记文件写入，避免并发覆盖。
    pub(crate) temp_session_persist_lock: Arc<std::sync::Mutex<()>>,
    pub(crate) data_root: PathBuf,
    pub(crate) cache_dir: PathBuf,
    pub(crate) events: EventBus,
}

impl Backend {
    /// 打开注册表并恢复上次未完成的下载任务。
    pub fn open(data_root: &Path, cache_dir: &Path) -> Result<Self, ManagerError> {
        std::fs::create_dir_all(data_root).map_err(|error| {
            ManagerError::Internal(format!("failed to create data dir: {error}"))
        })?;
        std::fs::create_dir_all(cache_dir).map_err(|error| {
            ManagerError::Internal(format!("failed to create cache dir: {error}"))
        })?;
        let database_path = data_root.join(crate::paths::DATABASE_FILE_NAME);
        let legacy_database_path = data_root.join(crate::paths::LEGACY_DATABASE_FILE_NAME);
        migrate_legacy_database(&legacy_database_path, &database_path)?;
        let registry = ClientRegistry::open(&database_path)?;
        #[cfg(target_os = "windows")]
        {
            let autostart = registry
                .load_app_settings()
                .map(|settings| settings.autostart)
                .unwrap_or(false);
            if autostart {
                // 升级后二进制与自启项已改名，启动时主动刷新登录项，避免等待用户再次保存设置。
                if let Err(error) = system::set_autostart_registry(true) {
                    log::error!("failed to migrate autostart registry entry on startup: {error}");
                }
            } else {
                system::cleanup_legacy_autostart_value();
            }
        }
        let manager = DownloadManager::default();
        if let Err(error) = manager.recover_from_registry(&registry) {
            log::error!("failed to recover download jobs from registry: {error}");
        }
        let backend = Self {
            registry,
            manager,
            download_starts: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            download_start_notify: Arc::new(tokio::sync::Notify::new()),
            scan_cancel: Arc::new(ScanCancelState::default()),
            prepare_cancel: Arc::new(PrepareCancelState::default()),
            official_install_busy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            storage_maintenance: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            temp_session_installations: Arc::new(std::sync::Mutex::new(load_temp_session_flags(
                data_root,
            ))),
            temp_session_persist_lock: Arc::new(std::sync::Mutex::new(())),
            data_root: data_root.to_path_buf(),
            cache_dir: cache_dir.to_path_buf(),
            events: EventBus::new(),
        };
        startup::run_startup_cleanup(&backend);
        backend.settle_open_play_sessions();
        backend.settle_orphan_temp_sessions();
        Ok(backend)
    }

    /// 订阅后端事件。
    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.events.subscribe()
    }

    /// 返回事件总线克隆。
    pub fn event_bus(&self) -> EventBus {
        self.events.clone()
    }

    /// 启动时汇总信息：版本、数据目录、缓存目录、是否便携模式。
    pub fn startup_info(&self, data_root: &Path) -> StartupInfo {
        StartupInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: data_root.to_string_lossy().replace('\\', "/"),
            cache_dir: self.cache_dir.to_string_lossy().replace('\\', "/"),
            portable: crate::paths::is_portable(),
        }
    }

    /// 验证一个客户端目录。
    pub fn validate_client_dir(&self, path: &Path) -> Result<ClientInstallation, ManagerError> {
        crate::client_scan::validate_client_dir(path)
    }

    /// 验证并保存客户端安装记录。
    ///
    /// `custom_name` 非空时覆盖自动识别的展示名并记忆为自定义名称。
    pub fn upsert_client_installation(
        &self,
        install_dir: &str,
        is_default: bool,
        custom_name: Option<&str>,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let mut client = self.validate_client_dir(Path::new(install_dir))?;
        if client.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "客户端目录结构不完整，无法保存：{:?}",
                client.health
            )));
        }
        instances::classify_installation_instance(&self.data_root, &mut client)?;
        if is_default && crate::client_scan::is_local_smoke_tmp_path(Path::new(&client.install_dir))
        {
            return Err(ManagerError::Internal(
                "local smoke client cannot be saved as default".to_string(),
            ));
        }
        if let Ok(Some(existing)) = self.registry.client_installation_by_id(&client.id) {
            merge_existing_client_state(&mut client, &existing);
        }
        client.is_default = is_default;
        let custom_name = custom_name.map(str::trim).filter(|name| !name.is_empty());
        if let Some(name) = custom_name {
            apply_custom_name(&mut client, name);
        }
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 更新指定安装记录的高级启动设置。
    ///
    /// 保存前按真实客户端目录校验参数、工作目录、环境变量与临时配置脚本路径，
    /// 避免把无法启动的配置写入注册表。
    pub fn update_client_launch_options(
        &self,
        id: &str,
        options: crate::models::LaunchOptions,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let mut client = self
            .registry
            .client_installation_by_id(id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {id}"))
            })?;
        crate::process::resolve_launch_target_with_options(
            Path::new(&client.executable_path),
            &options,
        )?;
        client.launch_options = options;
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 更新指定安装记录的自动更新策略。
    pub fn update_client_update_policy(
        &self,
        id: &str,
        mut policy: crate::models::ClientAutoUpdatePolicy,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let mut client = self
            .registry
            .client_installation_by_id(id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {id}"))
            })?;
        policy.skipped_version = policy
            .skipped_version
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        policy.pinned_version = policy
            .pinned_version
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if policy.skipped_version.is_some() && policy.pinned_version.is_some() {
            return Err(ManagerError::Internal(
                "skipped_version and pinned_version cannot both be set".to_string(),
            ));
        }
        client.auto_update_policy = policy;
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 重命名已登记客户端。非空名称持久化为自定义名称。
    pub fn rename_client_installation(
        &self,
        id: &str,
        name: &str,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ManagerError::Internal("客户端名称不能为空".to_string()));
        }
        let mut client = self
            .registry
            .client_installation_by_id(id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {id}"))
            })?;
        apply_custom_name(&mut client, trimmed);
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 从注册表移除客户端记录，不删除磁盘文件。
    pub fn remove_client_installation(&self, id: &str) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        self.registry.remove_client_installation(id)
    }

    /// 设置默认客户端，并重新验证目录健康与启动兼容性。
    pub fn set_default_client(&self, id: &str) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        let client = self
            .registry
            .client_installation_by_id(id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {id}"))
            })?;
        let verified = self.validate_client_dir(Path::new(&client.install_dir))?;
        if verified.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "客户端目录结构不完整，不能设为默认：{:?}",
                verified.health
            )));
        }
        if !verified.compatibility.can_launch {
            return Err(ManagerError::Internal(
                "客户端兼容性诊断未通过，不能设为默认".to_string(),
            ));
        }
        self.registry.set_default_client(id)
    }

    /// 列出全部已保存客户端。
    pub fn list_clients(&self) -> Result<Vec<ClientInstallation>, ManagerError> {
        self.registry.list_client_installations()
    }

    /// 读取默认客户端。
    pub fn default_client(&self) -> Result<Option<ClientInstallation>, ManagerError> {
        self.registry.get_default_client()
    }

    /// 读取全部客户端的安装历史。
    pub fn list_all_install_history(&self) -> Result<Vec<InstallHistoryRecord>, ManagerError> {
        self.registry.list_all_install_history()
    }

    /// 读取指定客户端的安装历史（保留兼容调用）。
    pub fn list_install_history(
        &self,
        client_installation_id: &str,
    ) -> Result<Vec<InstallHistoryRecord>, ManagerError> {
        self.registry.list_install_history(client_installation_id)
    }

    /// 读取应用设置。
    pub fn load_settings(&self) -> Result<AppSettings, ManagerError> {
        self.registry.load_app_settings()
    }

    /// 保存应用设置，并在 Windows 上同步开机自启注册表项。
    ///
    /// 注册表同步失败时回滚 SQLite 中的设置，避免界面与持久化状态不一致。
    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, ManagerError> {
        self.ensure_storage_idle()?;
        let previous = self.registry.load_app_settings().ok();
        self.registry.save_app_settings(settings)?;
        #[cfg(target_os = "windows")]
        if let Err(error) = system::set_autostart_registry(settings.autostart) {
            if let Some(previous) = previous {
                let _ = self.registry.save_app_settings(&previous);
            }
            return Err(error);
        }
        Ok(settings.clone())
    }

    /// 判断指定客户端是否正在运行。
    pub fn is_client_running(&self, path: &Path) -> Result<bool, ManagerError> {
        crate::process::is_client_running(path)
    }

    /// 使用当前活动共享配置启动指定客户端，并在后台监控退出。
    pub fn launch_client(&self, path: &str) -> Result<(), ManagerError> {
        self.launch_client_with_profile(path, None)
    }

    /// 启动指定客户端；`profile_id` 非空时仅本次启动前切换到该配置方案。
    pub fn launch_client_with_profile(
        &self,
        path: &str,
        profile_id: Option<&str>,
    ) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        if self.is_client_running(Path::new(path)).unwrap_or(false) {
            return Err(ManagerError::Internal(
                "客户端已在运行中，无需重复启动。".to_string(),
            ));
        }
        let matched_client = self
            .registry
            .list_client_installations()
            .ok()
            .and_then(|clients| {
                clients
                    .into_iter()
                    .find(|client| client.executable_path.eq_ignore_ascii_case(path))
            });
        let options = matched_client
            .as_ref()
            .map(|client| client.launch_options.clone())
            .unwrap_or_default();
        let has_temp_script = options
            .session_config_script
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if has_temp_script && profile_id.is_some() {
            return Err(ManagerError::Internal(
                "本次启动脚本不能与切换配置方案同时使用，请只选择一种方式。".to_string(),
            ));
        }
        if !has_temp_script {
            self.prepare_config_profile_for_launch(matched_client.as_ref(), profile_id)?;
        }
        if let Some(installation) = matched_client.as_ref() {
            self.prepare_temp_session_for_launch(installation, &options, has_temp_script)?;
        }
        if let Some(install_dir) = Path::new(path).parent() {
            self.reapply_steam_override_if_needed(&install_dir.to_string_lossy())?;
        }
        let probe = crate::process::launch_executable_with_options_and_probe(
            path,
            &options,
            Duration::from_secs(LAUNCH_PROBE_TIMEOUT_SECS),
        )?;
        if probe.status == crate::registry::LaunchProbeStatus::Exited {
            if let Some(installation) = matched_client.as_ref() {
                let _ = self.clear_temp_session_snapshot(&installation.id);
            }
            return Err(ManagerError::Internal(format!(
                "客户端启动后立即退出：{}",
                probe.message
            )));
        }
        let client_installation_id = matched_client.as_ref().map(|client| client.id.clone());
        if let Some(id) = client_installation_id.as_deref() {
            if has_temp_script {
                self.mark_temp_session_flag(id);
            } else {
                self.clear_temp_session_flag(id);
            }
        }
        let play_client = matched_client
            .as_ref()
            .map(PlayClientInfo::from_client)
            .unwrap_or_else(|| PlayClientInfo::from_unknown_path(path));
        self.monitor_client_exit(
            path.to_string(),
            client_installation_id,
            play_client,
            probe.status == crate::registry::LaunchProbeStatus::Verified,
        );
        Ok(())
    }

    /// 重新验证并启动默认客户端，同时写入启动探测结果。
    pub fn launch_default_client(&self) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let client = self.registry.get_default_client()?.ok_or_else(|| {
            ManagerError::NotFound("default client is not configured".to_string())
        })?;
        let mut verified = self.validate_client_dir(Path::new(&client.install_dir))?;
        // 扫描/校验得到的结构不包含用户持久化的高级启动设置，默认启动需使用注册表记录。
        verified.launch_options = client.launch_options.clone();
        if verified.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "default client is not healthy before launch: {:?}",
                verified.health
            )));
        }
        if !verified.compatibility.can_launch {
            return Err(ManagerError::Internal(
                "default client is not compatible with this machine".to_string(),
            ));
        }
        if self
            .is_client_running(Path::new(&verified.executable_path))
            .unwrap_or(false)
        {
            return Err(ManagerError::Internal(
                "客户端已在运行中，无需重复启动。".to_string(),
            ));
        }
        if let Some(install_dir) = Path::new(&verified.executable_path).parent() {
            self.reapply_steam_override_if_needed(&install_dir.to_string_lossy())?;
        }
        self.prepare_temp_session_for_launch_options(&client, &verified.launch_options)?;
        let probe = crate::process::launch_prevalidated_with_options_and_probe(
            &verified.executable_path,
            &verified.launch_options,
            Duration::from_secs(LAUNCH_PROBE_TIMEOUT_SECS),
        )?;
        if let Err(error) =
            self.registry
                .record_launch_probe_result(crate::registry::LaunchProbeRecord {
                    client_installation_id: &client.id,
                    status: probe.status,
                    message: &probe.message,
                })
        {
            // 探测结果写入失败不影响已经启动的客户端和后续退出监控。
            log::error!("failed to record launch probe result: {error}");
        }
        if probe.status == crate::registry::LaunchProbeStatus::Exited {
            let _ = self.clear_temp_session_snapshot(&client.id);
            return Err(ManagerError::Internal(format!(
                "客户端启动后立即退出：{}",
                probe.message
            )));
        }
        if verified
            .launch_options
            .session_config_script
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
        {
            self.mark_temp_session_flag(&client.id);
        } else {
            self.clear_temp_session_flag(&client.id);
        }
        self.monitor_client_exit(
            verified.executable_path.clone(),
            Some(client.id.clone()),
            PlayClientInfo::from_client(&client),
            probe.status == crate::registry::LaunchProbeStatus::Verified,
        );
        Ok(verified)
    }

    /// 加载并校验自维护 manifest。
    pub async fn load_manifest(
        &self,
        url: String,
        network_route: Option<NetworkRouteConfig>,
    ) -> Result<UpdateManifest, ManagerError> {
        crate::manifest::fetch_manifest_with_route(
            &url,
            network_route.as_ref(),
            Some(&self.cache_dir),
        )
        .await
    }

    /// 检查客户端更新。
    ///
    /// 官方 DDNet / Teeworlds 在未显式启用高级 manifest 时走官方版本索引，
    /// 其余客户端继续走 catalog / manifest 更新源。
    pub async fn check_client_update(
        &self,
        request: CheckClientUpdateRequest,
    ) -> Result<ClientUpdateCheck, ManagerError> {
        let installations = self.registry.list_client_installations()?;
        let selected = request
            .client_installation_id
            .as_deref()
            .and_then(|id| installations.iter().find(|client| client.id == id))
            .or_else(|| {
                installations.iter().find(|client| {
                    crate::client_catalog::normalize_client_id(&client.client_id)
                        == crate::client_catalog::normalize_client_id(&request.client_id)
                        && client.is_default
                })
            });
        let current_version = selected.and_then(|client| client.version.clone());
        let current_version_for_recheck = current_version.clone();
        let mut check = if !request.use_manifest_source
            && crate::official_releases::supports_official_version_history(&request.client_id)
        {
            let releases = self.list_official_releases(&request.client_id).await?;
            versions::official_update_check(
                &request.client_id,
                &request.channel,
                current_version.as_deref(),
                &releases,
            )
        } else {
            if download::request_requires_manifest_url(&request) {
                download::required_manifest_url(request.manifest_url.as_deref())?;
            }
            crate::update_source::check_client_update(
                &request,
                current_version,
                Some(&self.cache_dir),
            )
            .await?
        };
        if let Some(client) = selected {
            apply_client_update_policy(&mut check, &client.auto_update_policy);
        }
        // Setup 形态实例优先获取 Setup 安装包；7z/便携实例继续按 catalog 顺序优先 7z。
        if let Some(client) = selected {
            if preferred_asset_for_installation(client).is_some()
                && check.action == crate::models::UpdateAction::Download
                && !check.asset.asset_url.to_ascii_lowercase().ends_with(".exe")
            {
                let preferred = preferred_asset_for_installation(client);
                let mut updated = crate::update_source::check_client_update_with_preference(
                    &request,
                    current_version_for_recheck,
                    Some(&self.cache_dir),
                    preferred,
                )
                .await?;
                apply_client_update_policy(&mut updated, &client.auto_update_policy);
                check = updated;
            }
        }
        Ok(check)
    }

    /// 当前启动器版本。
    pub fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

/// 首次升级到新品牌文件名时用 SQLite `VACUUM INTO` 生成一致快照。
///
/// 旧库及其 `-wal` / `-journal` 关联文件先复制到临时库（`-shm` 由 SQLite 重建，
/// 不直接复制避免共享内存索引陈旧），再导出到临时快照并原子改名；
/// 原始旧文件保持不变作为备份，避免直接复制主文件丢失未检查点事务。
fn migrate_legacy_database(legacy: &Path, target: &Path) -> Result<(), ManagerError> {
    if target.exists() || !legacy.exists() {
        return Ok(());
    }
    let tmp_db = target.with_extension("sqlite.migrating");
    let tmp_out = target.with_extension("sqlite.migrating.out");
    cleanup_migration_temp(&tmp_db, &tmp_out);
    let result = (|| -> Result<(), ManagerError> {
        std::fs::copy(legacy, &tmp_db).map_err(|error| {
            ManagerError::Internal(format!("failed to copy legacy database: {error}"))
        })?;
        for suffix in ["-wal", "-journal"] {
            let source = append_path_suffix(legacy, suffix);
            if source.exists() {
                let destination = append_path_suffix(&tmp_db, suffix);
                std::fs::copy(&source, &destination).map_err(|error| {
                    ManagerError::Internal(format!(
                        "failed to copy legacy database sidecar {suffix}: {error}"
                    ))
                })?;
            }
        }
        {
            let connection = rusqlite::Connection::open(&tmp_db).map_err(|error| {
                ManagerError::Internal(format!("failed to open legacy database copy: {error}"))
            })?;
            let output = tmp_out.to_string_lossy().to_string();
            connection
                .execute("VACUUM INTO ?1", rusqlite::params![output])
                .map_err(|error| {
                    ManagerError::Internal(format!("failed to snapshot legacy database: {error}"))
                })?;
        }
        std::fs::rename(&tmp_out, target).map_err(|error| {
            ManagerError::Internal(format!("failed to migrate legacy database: {error}"))
        })
    })();
    cleanup_migration_temp(&tmp_db, &tmp_out);
    result
}

/// 清理数据库迁移产生的临时库与 SQLite 关联文件。
fn cleanup_migration_temp(tmp_db: &Path, tmp_out: &Path) {
    for path in [
        tmp_db.to_path_buf(),
        tmp_out.to_path_buf(),
        append_path_suffix(tmp_db, "-wal"),
        append_path_suffix(tmp_db, "-shm"),
        append_path_suffix(tmp_db, "-journal"),
    ] {
        let _ = std::fs::remove_file(path);
    }
}

/// 在路径末尾追加 SQLite 关联文件后缀（如 `-wal`）。
fn append_path_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

/// Setup 形态的 QmClient 安装目录优先获取 Setup 安装包。
pub(crate) fn preferred_asset_for_installation(
    client: &ClientInstallation,
) -> Option<&'static str> {
    if crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient"
        && Path::new(&client.install_dir)
            .join("QmClient-Setup.ini")
            .is_file()
    {
        if cfg!(target_arch = "aarch64") {
            Some("QmClient-Setup-arm64.exe")
        } else {
            Some("QmClient-Setup.exe")
        }
    } else {
        None
    }
}

/// 根据客户端自动更新策略过滤检查结果。
fn apply_client_update_policy(
    check: &mut ClientUpdateCheck,
    policy: &crate::models::ClientAutoUpdatePolicy,
) {
    if !check.needs_update {
        return;
    }
    if let Some(skipped) = policy.skipped_version.as_deref() {
        if skipped == check.latest_version {
            check.needs_update = false;
            check.action = crate::models::UpdateAction::None;
            check.reason = crate::models::UpdateCheckReason::AutoUpdateDisabled;
            check.message = Some(format!("已跳过版本 {}。", check.latest_version));
            return;
        }
    }
    if let Some(pinned) = policy.pinned_version.as_deref() {
        if check.current_version.as_deref() == Some(pinned) {
            check.needs_update = false;
            check.action = crate::models::UpdateAction::None;
            check.reason = crate::models::UpdateCheckReason::AutoUpdateDisabled;
            check.message = Some(format!("已锁定当前版本 {}。", pinned));
            return;
        }
    }
    if check.action == crate::models::UpdateAction::Download
        && (policy.install == crate::models::UpdateInstallPolicy::NotifyOnly
            || policy.download == crate::models::UpdateDownloadPolicy::Never)
    {
        check.action = crate::models::UpdateAction::None;
        check.reason = crate::models::UpdateCheckReason::AutoUpdateDisabled;
        check.message = Some("当前更新策略仅提示新版本，不自动下载。".to_string());
    }
}

/// 应用用户自定义展示名称。
fn apply_custom_name(client: &mut ClientInstallation, name: &str) {
    client.custom_name = Some(name.to_string());
    client.display_name = name.to_string();
}

/// 合并重新验证目录时丢失的运行时状态（自定义名称、启动探测、来源与版本）。
fn merge_existing_client_state(client: &mut ClientInstallation, existing: &ClientInstallation) {
    if let Some(custom_name) = existing.custom_name.clone() {
        client.custom_name = Some(custom_name.clone());
        client.display_name = custom_name;
    }
    if client.version.is_none() {
        client.version = existing.version.clone();
    }
    if existing.manager_owned {
        client.manager_owned = true;
        client.install_source = existing.install_source.clone();
    }
    if existing.profile_mode == crate::models::ClientProfileMode::Isolated {
        client.profile_mode = crate::models::ClientProfileMode::Isolated;
    }
    if existing.update_policy == crate::models::ClientUpdatePolicy::Notify {
        client.update_policy = crate::models::ClientUpdatePolicy::Notify;
    }
    client.auto_update_policy = existing.auto_update_policy.clone();
    client.launch_options = existing.launch_options.clone();
    if existing.compatibility.launch_verified {
        client.compatibility.launch_verified = true;
        client.compatibility.last_launch_result = existing.compatibility.last_launch_result.clone();
        client.compatibility.status = crate::models::CompatibilityStatus::Verified;
    }
}

#[cfg(test)]
#[path = "test/service.rs"]
mod tests;
