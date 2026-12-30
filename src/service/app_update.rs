//! 启动器自更新业务编排：检查、下载、校验、签名验证与 helper 应用。

use super::Backend;
use crate::app_update::{
    build_helper_args, detect_install_mode, select_launcher_asset, verify_update_asset_signature,
    AppUpdatePhase, HelperRequest, LaunchInstallMode, LauncherAssetKind, UpdateTransaction,
    UPDATE_STATE_FILE_NAME,
};
use crate::download::{download_asset_to_file, verify_downloaded_file, DownloadFileRequest};
use crate::error::ManagerError;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// 启动器自更新检查、下载与安装状态快照。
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
    /// 当前事务阶段。
    pub phase: AppUpdatePhase,
    /// 当前安装形态（安装版 / 便携版）。
    pub install_mode: LaunchInstallMode,
    /// 目标资产类型。
    pub asset_kind: Option<LauncherAssetKind>,
    /// 目标资产文件名。
    pub asset_name: Option<String>,
    /// 目标资产大小。
    pub expected_size: Option<u64>,
    /// 已下载字节数。
    pub downloaded_bytes: u64,
    /// 下载缓存路径。
    pub cache_path: Option<String>,
    /// 最近一次错误。
    pub error: Option<String>,
}

/// 启动器自更新下载进度事件节流间隔。
const APP_UPDATE_PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

/// 下载阶段持久化更新状态所需的字段快照。
#[derive(Clone)]
struct AppUpdateDownloadPlan {
    asset_url: String,
    cache_path: PathBuf,
    expected_size: u64,
    sha256: String,
    kind: LauncherAssetKind,
}

/// 从事务状态提取下载计划。
fn app_update_download_plan(
    state: &crate::app_update::AppUpdateState,
) -> Result<AppUpdateDownloadPlan, ManagerError> {
    Ok(AppUpdateDownloadPlan {
        asset_url: state
            .asset_url
            .clone()
            .ok_or_else(|| ManagerError::Internal("missing asset url".to_string()))?,
        cache_path: PathBuf::from(
            state
                .cache_path
                .as_deref()
                .ok_or_else(|| ManagerError::Internal("missing cache path".to_string()))?,
        ),
        expected_size: state.expected_size.unwrap_or(0),
        sha256: state
            .expected_sha256
            .clone()
            .ok_or_else(|| ManagerError::Internal("missing expected sha256".to_string()))?,
        kind: state
            .asset_kind
            .ok_or_else(|| ManagerError::Internal("missing asset kind".to_string()))?,
    })
}

/// 应用阶段需要的资产校验与 helper 参数信息。
struct AppUpdateApplyPlan {
    asset_path: PathBuf,
    sha256: String,
    kind: LauncherAssetKind,
    expected_size: u64,
}

fn app_update_apply_plan(
    state: &crate::app_update::AppUpdateState,
) -> Result<AppUpdateApplyPlan, ManagerError> {
    Ok(AppUpdateApplyPlan {
        asset_path: PathBuf::from(
            state
                .cache_path
                .as_deref()
                .ok_or_else(|| ManagerError::Internal("missing cache path".to_string()))?,
        ),
        sha256: state
            .expected_sha256
            .clone()
            .ok_or_else(|| ManagerError::Internal("missing expected sha256".to_string()))?,
        kind: state
            .asset_kind
            .ok_or_else(|| ManagerError::Internal("missing asset kind".to_string()))?,
        expected_size: state.expected_size.unwrap_or(0),
    })
}

impl Backend {
    fn app_update_state_path(&self) -> PathBuf {
        self.data_root.join(UPDATE_STATE_FILE_NAME)
    }

    fn app_update_snapshot(&self, tx: &UpdateTransaction) -> AppUpdateCheck {
        let state = tx.state();
        let has_update =
            state.target_version.is_some() && !matches!(state.phase, AppUpdatePhase::Idle);
        AppUpdateCheck {
            current_version: state.current_version.clone(),
            latest_version: state.target_version.clone().unwrap_or_default(),
            has_update,
            release_url: state.release_url.clone().unwrap_or_default(),
            release_notes: state.release_notes.clone(),
            phase: state.phase,
            install_mode: detect_install_mode(crate::paths::is_portable()),
            asset_kind: state.asset_kind,
            asset_name: state.asset_name.clone(),
            expected_size: state.expected_size,
            downloaded_bytes: state.downloaded_bytes,
            cache_path: state.cache_path.clone(),
            error: state.error.clone(),
        }
    }

    /// 启动器自更新处于下载/应用阶段时拒绝并发的客户端下载与安装。
    pub(crate) fn ensure_launcher_update_idle(&self) -> Result<(), ManagerError> {
        let state_path = self.app_update_state_path();
        if !state_path.is_file() {
            return Ok(());
        }
        let tx = UpdateTransaction::load_or_new(&state_path)?;
        if matches!(
            tx.state().phase,
            AppUpdatePhase::Downloading
                | AppUpdatePhase::Verifying
                | AppUpdatePhase::Applying
                | AppUpdatePhase::RestartPending
        ) {
            return Err(ManagerError::Internal(
                "启动器自更新正在进行，请先完成或等待启动器更新结束。".to_string(),
            ));
        }
        Ok(())
    }

    fn ensure_no_active_client_update(&self) -> Result<(), ManagerError> {
        if self.manager.has_active_operations()?
            || self
                .official_install_busy
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(ManagerError::Internal(
                "客户端下载或安装任务进行中，请等待完成后再更新启动器。".to_string(),
            ));
        }
        Ok(())
    }

    /// 读取持久化更新状态，不访问网络、不修改阶段。
    pub fn load_app_update_state(&self) -> Result<AppUpdateCheck, ManagerError> {
        let tx = UpdateTransaction::load_or_new(self.app_update_state_path())?;
        Ok(self.app_update_snapshot(&tx))
    }

    /// 检查启动器自身更新，并把可用资产写入更新事务。
    pub async fn check_app_update(&self) -> Result<AppUpdateCheck, ManagerError> {
        let state_path = self.app_update_state_path();
        let mut tx = UpdateTransaction::load_or_new(&state_path)?;
        match tx.state().phase {
            AppUpdatePhase::Available | AppUpdatePhase::Ready => {
                return Ok(self.app_update_snapshot(&tx));
            }
            AppUpdatePhase::Checking | AppUpdatePhase::Downloading | AppUpdatePhase::Verifying => {
                // 进程重启后这些阶段没有对应的在途任务，归零后重新检查。
                tx.reset()?;
            }
            AppUpdatePhase::Applying | AppUpdatePhase::RestartPending => {
                if update_helper_running() {
                    return Ok(self.app_update_snapshot(&tx));
                }
                let message = "上次启动器更新应用未完成（helper 未运行），请重试。".to_string();
                let _ = tx.fail(message.clone());
                return Err(ManagerError::Internal(message));
            }
            AppUpdatePhase::Idle | AppUpdatePhase::Failed => {}
        }
        tx.begin_check()?;
        let settings = self.load_settings().unwrap_or_default();
        let release = match crate::github_release::fetch_latest_github_release(
            "wuqie-xuanzhao",
            "DDNet-Launcher",
            settings.network_route.as_ref(),
        )
        .await
        {
            Ok(release) => release,
            Err(error) => {
                let _ = tx.fail(error.to_string());
                return Err(error);
            }
        };
        let latest_version = release
            .tag_name
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();
        let current_version = tx.state().current_version.clone();
        if !crate::version::is_update_needed(Some(&current_version), &latest_version) {
            tx.reset()?;
            return Ok(AppUpdateCheck {
                current_version,
                latest_version,
                has_update: false,
                release_url: release.html_url,
                release_notes: release.body,
                phase: AppUpdatePhase::Idle,
                install_mode: detect_install_mode(crate::paths::is_portable()),
                asset_kind: None,
                asset_name: None,
                expected_size: None,
                downloaded_bytes: 0,
                cache_path: None,
                error: None,
            });
        }
        let mode = detect_install_mode(crate::paths::is_portable());
        let asset = match select_launcher_asset(&release, mode) {
            Ok(asset) => asset,
            Err(error) => {
                let _ = tx.fail(error.to_string());
                return Err(error);
            }
        };
        tx.mark_available_in_cache(&asset, &self.cache_dir)?;
        Ok(self.app_update_snapshot(&tx))
    }

    /// 下载启动器更新资产并校验 SHA-256 与平台签名。
    pub async fn download_app_update(&self) -> Result<AppUpdateCheck, ManagerError> {
        let state_path = self.app_update_state_path();
        let mut tx = UpdateTransaction::load_or_new(&state_path)?;
        match tx.state().phase {
            AppUpdatePhase::Ready | AppUpdatePhase::Applying | AppUpdatePhase::RestartPending => {
                return Ok(self.app_update_snapshot(&tx))
            }
            AppUpdatePhase::Available => {}
            other => {
                return Err(ManagerError::Internal(format!(
                    "launcher update cannot start downloading in phase {other:?}"
                )));
            }
        }
        self.ensure_no_active_client_update()?;
        let plan = app_update_download_plan(tx.state())?;
        tx.begin_download()?;
        if let Err(error) = self.run_app_update_download(&mut tx, &plan).await {
            let _ = tx.fail(error.to_string());
            return Err(error);
        }
        tx.begin_verify()?;
        let verify_result = verify_update_asset(
            &plan.cache_path,
            &plan.sha256,
            plan.expected_size,
            plan.kind,
        );
        if let Err(error) = verify_result {
            let _ = tx.fail(error.to_string());
            return Err(error);
        }
        tx.mark_verified()?;
        Ok(self.app_update_snapshot(&tx))
    }

    async fn run_app_update_download(
        &self,
        tx: &mut UpdateTransaction,
        plan: &AppUpdateDownloadPlan,
    ) -> Result<(), ManagerError> {
        let settings = self.load_settings().unwrap_or_default();
        let mirror_prefixes = crate::mirror::resolve_prefixes(&settings.mirror_prefixes);
        let mut extra_hosts = settings.extra_trusted_hosts.clone();
        for host in crate::mirror::extract_mirror_hosts(&mirror_prefixes) {
            if !extra_hosts
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&host))
            {
                extra_hosts.push(host);
            }
        }
        let candidate_urls = crate::mirror::build_candidate_urls(&plan.asset_url, &mirror_prefixes);
        let route = settings.network_route.clone();
        let mut last_persist = Instant::now();
        download_asset_to_file(
            DownloadFileRequest {
                asset_url: &plan.asset_url,
                cache_path: &plan.cache_path,
                expected_size: plan.expected_size,
                route: route.as_ref(),
                candidate_urls: &candidate_urls,
                extra_hosts: &extra_hosts,
            },
            None,
            |downloaded_bytes| {
                if last_persist.elapsed() >= APP_UPDATE_PROGRESS_INTERVAL {
                    last_persist = Instant::now();
                    let _ = tx.update_download_progress(downloaded_bytes);
                }
                true
            },
        )
        .await?;
        tx.update_download_progress(plan.expected_size)
    }

    /// 启动独立 helper 应用已校验的启动器更新，返回后调用方应退出当前进程。
    pub fn apply_app_update(&self) -> Result<AppUpdateCheck, ManagerError> {
        let state_path = self.app_update_state_path();
        let mut tx = UpdateTransaction::load_or_new(&state_path)?;
        if matches!(
            tx.state().phase,
            AppUpdatePhase::Applying | AppUpdatePhase::RestartPending
        ) {
            return Ok(self.app_update_snapshot(&tx));
        }
        if tx.state().phase != AppUpdatePhase::Ready {
            return Err(ManagerError::Internal(format!(
                "launcher update is not ready to apply: {:?}",
                tx.state().phase
            )));
        }
        self.ensure_no_active_client_update()?;
        let plan = app_update_apply_plan(tx.state())?;
        if let Err(error) = verify_update_asset(
            &plan.asset_path,
            &plan.sha256,
            plan.expected_size,
            plan.kind,
        ) {
            let _ = tx.fail(error.to_string());
            return Err(error);
        }
        let (current_exe, install_dir) = current_install_paths(plan.kind)?;
        tx.begin_apply()?;
        tx.mark_restart_pending()?;
        if let Err(error) = spawn_update_helper(&current_exe, &install_dir, &plan, &state_path) {
            let _ = tx.fail(error.to_string());
            return Err(error);
        }
        Ok(self.app_update_snapshot(&tx))
    }
}

/// 检测是否仍有启动器自更新 helper 进程存活。
fn update_helper_running() -> bool {
    let Ok(mut system) = sysinfo::System::new() else {
        return false;
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|process| {
        process
            .cmd()
            .iter()
            .any(|arg| arg.eq_ignore_ascii_case(crate::app_update::HELPER_APPLY_FLAG))
    })
}

fn verify_update_asset(
    path: &std::path::Path,
    sha256: &str,
    expected_size: u64,
    kind: LauncherAssetKind,
) -> Result<(), ManagerError> {
    verify_downloaded_file(path, sha256, expected_size).and_then(|()| {
        if kind == LauncherAssetKind::SetupExe {
            verify_update_asset_signature(path)
        } else {
            Ok(())
        }
    })
}

fn current_install_paths(kind: LauncherAssetKind) -> Result<(PathBuf, PathBuf), ManagerError> {
    let current_exe = std::env::current_exe().map_err(|error| {
        ManagerError::Internal(format!("failed to resolve current executable: {error}"))
    })?;
    let install_dir = current_exe
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| {
            ManagerError::Internal("current executable has no installation directory".to_string())
        })?
        .to_path_buf();
    if kind == LauncherAssetKind::PortableZip && !install_dir.join(".portable").is_file() {
        return Err(ManagerError::Internal(
            "portable update requires a portable installation with .portable marker".to_string(),
        ));
    }
    Ok((current_exe, install_dir))
}

fn spawn_update_helper(
    current_exe: &std::path::Path,
    install_dir: &std::path::Path,
    plan: &AppUpdateApplyPlan,
    state_path: &std::path::Path,
) -> Result<(), ManagerError> {
    let helper_dir = std::env::temp_dir().join(format!(
        "ddnet-launcher-update-helper-{}-{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    let helper_name = current_exe
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "ddnet-launcher-helper.exe".into());
    let helper_exe = helper_dir.join(helper_name);
    let spawn_result = (|| -> Result<(), ManagerError> {
        std::fs::create_dir_all(&helper_dir).map_err(|error| {
            ManagerError::Internal(format!("failed to create helper directory: {error}"))
        })?;
        std::fs::copy(current_exe, &helper_exe).map_err(|error| {
            ManagerError::Internal(format!("failed to copy update helper: {error}"))
        })?;
        let request = HelperRequest {
            parent_pid: std::process::id(),
            kind: plan.kind,
            asset: plan.asset_path.clone(),
            install_dir: install_dir.to_path_buf(),
            restart_exe: current_exe.to_path_buf(),
            expected_sha256: Some(plan.sha256.clone()),
            state_file: Some(state_path.to_path_buf()),
        };
        let args = build_helper_args(&request);
        let mut command = Command::new(&helper_exe);
        command.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.spawn().map_err(|error| {
            ManagerError::Internal(format!("failed to spawn update helper: {error}"))
        })?;
        Ok(())
    })();
    if let Err(error) = spawn_result {
        let _ = std::fs::remove_dir_all(&helper_dir);
        return Err(error);
    }
    Ok(())
}
