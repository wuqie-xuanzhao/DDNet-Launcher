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
/// 启动后首次探测延迟（秒）。
const MONITOR_STARTUP_INITIAL_DELAY_SECS: u64 = 2;
/// 运行中轮询间隔（秒）。
const MONITOR_RUNNING_POLL_INTERVAL_SECS: u64 = 1;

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
        let registry = ClientRegistry::open(&data_root.join("ddnet-manager.sqlite"))?;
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
        if is_default && crate::client_scan::is_local_smoke_tmp_path(Path::new(&client.install_dir))
        {
            return Err(ManagerError::Internal(
                "local smoke client cannot be saved as default".to_string(),
            ));
        }
        client.is_default = is_default;
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 从注册表移除客户端记录，不删除磁盘文件。
    pub fn remove_client_installation(&self, id: &str) -> Result<(), ManagerError> {
        self.registry.remove_client_installation(id)
    }

    /// 设置默认客户端。
    pub fn set_default_client(&self, id: &str) -> Result<(), ManagerError> {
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

    /// 读取安装历史。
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
    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, ManagerError> {
        self.registry.save_app_settings(settings)?;
        #[cfg(target_os = "windows")]
        system::set_autostart_registry(settings.autostart)?;
        Ok(settings.clone())
    }

    /// 判断指定客户端是否正在运行。
    pub fn is_client_running(&self, path: &Path) -> Result<bool, ManagerError> {
        crate::process::is_client_running(path)
    }

    /// 启动指定客户端并在后台监控退出。
    pub fn launch_client(&self, path: &str) -> Result<(), ManagerError> {
        crate::process::launch_executable(path)?;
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
        self.monitor_client_exit(path.to_string(), client_id);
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
        let probe = crate::process::launch_executable_with_probe(
            &verified.executable_path,
            Duration::from_secs(2),
        )?;
        self.registry
            .record_launch_probe_result(crate::registry::LaunchProbeRecord {
                client_installation_id: &client.id,
                status: probe.status,
                message: &probe.message,
            })?;
        self.monitor_client_exit(verified.executable_path.clone(), Some(client.id.clone()));
        Ok(verified)
    }

    /// 后台等待被启动的客户端退出，并通知 UI 刷新状态。
    fn monitor_client_exit(&self, executable_path: String, client_installation_id: Option<String>) {
        let events = self.events.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(MONITOR_STARTUP_INITIAL_DELAY_SECS)).await;
            let path = std::path::PathBuf::from(&executable_path);
            let mut was_running = false;
            for _ in 0..MONITOR_STARTUP_MAX_POLLS {
                if let Ok(true) = crate::process::is_client_running(&path) {
                    was_running = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(MONITOR_STARTUP_POLL_INTERVAL_MS)).await;
            }
            if !was_running {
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
            "DDNet-Manager",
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
}
