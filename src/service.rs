//! 应用服务层：把界面需要的能力收敛为可直接调用的 Rust API。
//!
//! UI 通过 [`Backend`] 调用同步/异步方法，后台任务通过 [`EventBus`] 推送进度事件。

/// 下载任务管理与安装流程。
pub mod download;
/// 应用事件与进度载荷。
pub mod events;
/// 首次准备 DDNet 的流程服务。
pub mod fresh;
/// 安装事务与回滚。
pub mod install;
/// 客户端扫描服务。
pub mod scan;
mod startup;
mod system;

use crate::download::DownloadManager;
use crate::error::ManagerError;
use crate::models::{
    AppSettings, CheckClientUpdateRequest, ClientHealth, ClientInstallation, ClientUpdateCheck,
    InstallHistoryRecord, NetworkRouteConfig, UpdateManifest,
};
use crate::registry::ClientRegistry;
use crate::service::events::{AppEvent, EventBus};
use crate::service::fresh::PrepareCancelState;
use crate::service::scan::ScanCancelState;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

#[cfg(test)]
pub(crate) use system::reg_delete_indicates_value_missing;
/// 桌面快捷方式创建、磁盘探测与相关请求类型。
pub use system::{create_shortcuts, probe_disk, CreateShortcutsRequest, DiskProbe};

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

/// 软件自身更新检查结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct AppUpdateCheck {
    /// 当前版本。
    pub current_version: String,
    /// 最新版本。
    pub latest_version: String,
    /// 是否需要更新。
    pub has_update: bool,
    /// 发布页面地址。
    pub release_url: String,
    /// 更新说明。
    pub release_notes: Option<String>,
}

/// 客户端启动后的监控参数。
const MONITOR_STARTUP_MAX_POLLS: usize = 60;
/// 启动探测轮询间隔（毫秒）。
const MONITOR_STARTUP_POLL_INTERVAL_MS: u64 = 500;
/// 运行中轮询间隔（秒）。
const MONITOR_RUNNING_POLL_INTERVAL_SECS: u64 = 1;
/// 启动探测超时（秒）。
const LAUNCH_PROBE_TIMEOUT_SECS: u64 = 2;

/// 启动器后端状态。可在后台任务间克隆共享。
#[derive(Clone)]
pub struct Backend {
    pub(crate) registry: ClientRegistry,
    pub(crate) manager: DownloadManager,
    pub(crate) scan_cancel: Arc<ScanCancelState>,
    pub(crate) prepare_cancel: Arc<PrepareCancelState>,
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
        let manager = DownloadManager::default();
        if let Err(error) = manager.recover_from_registry(&registry) {
            eprintln!("failed to recover download jobs from registry: {error}");
        }
        let backend = Self {
            registry,
            manager,
            scan_cancel: Arc::new(ScanCancelState::default()),
            prepare_cancel: Arc::new(PrepareCancelState::default()),
            cache_dir: cache_dir.to_path_buf(),
            events: EventBus::new(),
        };
        startup::run_startup_cleanup(&backend);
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
    pub fn upsert_client_installation(
        &self,
        install_dir: &str,
        is_default: bool,
    ) -> Result<ClientInstallation, ManagerError> {
        let mut client = self.validate_client_dir(Path::new(install_dir))?;
        if client.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "客户端目录结构不完整，无法保存：{:?}",
                client.health
            )));
        }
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
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 从注册表移除客户端记录，不删除磁盘文件。
    pub fn remove_client_installation(&self, id: &str) -> Result<(), ManagerError> {
        self.registry.remove_client_installation(id)
    }

    /// 设置默认客户端，并重新验证目录健康与启动兼容性。
    pub fn set_default_client(&self, id: &str) -> Result<(), ManagerError> {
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

    /// 启动指定客户端并在后台监控退出。
    pub fn launch_client(&self, path: &str) -> Result<(), ManagerError> {
        let probe = crate::process::launch_executable_with_probe(
            path,
            Duration::from_secs(LAUNCH_PROBE_TIMEOUT_SECS),
        )?;
        if probe.status == crate::registry::LaunchProbeStatus::Exited {
            return Err(ManagerError::Internal(format!(
                "客户端启动后立即退出：{}",
                probe.message
            )));
        }
        let client_id = self
            .registry
            .list_client_installations()
            .ok()
            .and_then(|clients| {
                clients
                    .into_iter()
                    .find(|client| client.executable_path.eq_ignore_ascii_case(path))
                    .map(|client| client.id)
            });
        self.monitor_client_exit(
            path.to_string(),
            client_id,
            probe.status == crate::registry::LaunchProbeStatus::Verified,
        );
        Ok(())
    }

    /// 重新验证并启动默认客户端，同时写入启动探测结果。
    pub fn launch_default_client(&self) -> Result<ClientInstallation, ManagerError> {
        let client = self.registry.get_default_client()?.ok_or_else(|| {
            ManagerError::NotFound("default client is not configured".to_string())
        })?;
        let verified = self.validate_client_dir(Path::new(&client.install_dir))?;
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
        let probe = crate::process::launch_prevalidated_with_probe(
            &verified.executable_path,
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
            eprintln!("failed to record launch probe result: {error}");
        }
        if probe.status == crate::registry::LaunchProbeStatus::Exited {
            return Err(ManagerError::Internal(format!(
                "客户端启动后立即退出：{}",
                probe.message
            )));
        }
        self.monitor_client_exit(
            verified.executable_path.clone(),
            Some(client.id.clone()),
            probe.status == crate::registry::LaunchProbeStatus::Verified,
        );
        Ok(verified)
    }

    /// 后台等待被启动的客户端退出，并通知 UI 刷新状态。
    fn monitor_client_exit(
        &self,
        executable_path: String,
        client_installation_id: Option<String>,
        observed_on_launch: bool,
    ) {
        let events = self.events.clone();
        tokio::spawn(async move {
            let path = std::path::PathBuf::from(&executable_path);
            let mut observed = observed_on_launch;
            if !observed {
                for _ in 0..MONITOR_STARTUP_MAX_POLLS {
                    match crate::process::is_client_running(&path) {
                        Ok(true) => {
                            observed = true;
                            break;
                        }
                        Ok(false) => {}
                        Err(_) => return,
                    }
                    tokio::time::sleep(Duration::from_millis(MONITOR_STARTUP_POLL_INTERVAL_MS))
                        .await;
                }
            }
            if !observed {
                return;
            }
            loop {
                tokio::time::sleep(Duration::from_secs(MONITOR_RUNNING_POLL_INTERVAL_SECS)).await;
                match crate::process::is_client_running(&path) {
                    Ok(false) | Err(_) => break,
                    Ok(true) => {}
                }
            }
            events.emit(AppEvent::ClientExited {
                client_installation_id,
            });
        });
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
    pub async fn check_client_update(
        &self,
        request: CheckClientUpdateRequest,
    ) -> Result<ClientUpdateCheck, ManagerError> {
        if download::request_requires_manifest_url(&request) {
            download::required_manifest_url(request.manifest_url.as_deref())?;
        }
        let current_version = self
            .registry
            .list_client_installations()?
            .into_iter()
            .find(|client| {
                crate::client_catalog::normalize_client_id(&client.client_id)
                    == crate::client_catalog::normalize_client_id(&request.client_id)
                    && client.is_default
            })
            .and_then(|client| client.version);
        crate::update_source::check_client_update(&request, current_version, Some(&self.cache_dir))
            .await
    }

    /// 检查启动器自身更新（GitHub Release，仅提示，不自动替换）。
    pub async fn check_app_update(&self) -> Result<AppUpdateCheck, ManagerError> {
        let settings = self.load_settings().unwrap_or_default();
        let release = crate::github_release::fetch_latest_github_release(
            "wuqie-xuanzhao",
            "DDNet-Launcher",
            settings.network_route.as_ref(),
        )
        .await?;
        let current_version = env!("CARGO_PKG_VERSION").to_string();
        let latest_version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
        let has_update = crate::version::is_update_needed(Some(&current_version), &latest_version);
        Ok(AppUpdateCheck {
            current_version,
            latest_version,
            has_update,
            release_url: release.html_url,
            release_notes: release.body,
        })
    }

    /// 当前启动器版本。
    pub fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

/// 首次升级到新品牌文件名时复制旧数据库，保留旧文件作为只读备份。
fn migrate_legacy_database(legacy: &Path, target: &Path) -> Result<(), ManagerError> {
    if target.exists() || !legacy.exists() {
        return Ok(());
    }
    let tmp = target.with_extension("sqlite.migrating");
    let _ = std::fs::remove_file(&tmp);
    std::fs::copy(legacy, &tmp).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        ManagerError::Internal(format!("failed to copy legacy database: {error}"))
    })?;
    std::fs::rename(&tmp, target).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        ManagerError::Internal(format!("failed to migrate legacy database: {error}"))
    })
}

/// 合并重新验证目录时丢失的运行时状态（启动探测、来源与版本）。
fn merge_existing_client_state(client: &mut ClientInstallation, existing: &ClientInstallation) {
    if client.version.is_none() {
        client.version = existing.version.clone();
    }
    if existing.manager_owned {
        client.manager_owned = true;
        client.install_source = existing.install_source.clone();
    }
    if existing.compatibility.launch_verified {
        client.compatibility.launch_verified = true;
        client.compatibility.last_launch_result = existing.compatibility.last_launch_result.clone();
        client.compatibility.status = crate::models::CompatibilityStatus::Verified;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_launch_requires_default_client() {
        let dir = tempfile::tempdir().expect("临时目录");
        let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
        let error = backend
            .launch_default_client()
            .expect_err("未设置默认客户端时应拒绝启动");
        assert!(error.to_string().contains("default client"));
    }

    #[test]
    fn migrate_legacy_database_copies_once_without_overwriting_target() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy = dir.path().join("ddnet-manager.sqlite");
        let target = dir.path().join("ddnet-launcher.sqlite");
        std::fs::write(&legacy, b"legacy-db").expect("写入旧数据库");

        migrate_legacy_database(&legacy, &target).expect("迁移旧数据库");
        assert_eq!(std::fs::read(&target).expect("读取新数据库"), b"legacy-db");
        assert!(legacy.exists(), "旧数据库应保留作为备份");

        std::fs::write(&target, b"new-db").expect("写入新数据库");
        migrate_legacy_database(&legacy, &target).expect("不应覆盖已有新数据库");
        assert_eq!(std::fs::read(&target).expect("读取新数据库"), b"new-db");
    }
}
