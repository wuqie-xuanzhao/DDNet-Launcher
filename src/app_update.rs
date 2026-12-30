//! 启动器自更新事务与独立 apply helper。
//!
//! 状态机、资产选择与 CLI helper 都属于后端能力；界面与服务层只负责调用
//! `UpdateTransaction` 的方法与生成 helper 参数，不直接操作安装文件。

use crate::error::ManagerError;
use crate::github_release::{GitHubReleaseAsset, GitHubReleaseResponse};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

mod helper;
mod portable;
mod signature;
/// 启动器自更新 apply helper 的 CLI 参数、入口与请求结构。
pub use helper::{build_helper_args, parse_helper_args, run_helper_if_requested, HelperRequest};
#[cfg(test)]
pub(crate) use portable::{
    extract_portable_archive, swap_portable_executable, validate_zip_entry_name,
};
/// 校验启动器更新资产的平台签名（Windows Authenticode）。
pub use signature::verify_update_asset_signature;

/// 当前 `update-state.json` 结构版本。
pub const UPDATE_STATE_SCHEMA_VERSION: u32 = 1;
/// 更新状态文件名，位于应用数据根目录下。
pub const UPDATE_STATE_FILE_NAME: &str = "update-state.json";
/// helper 请求标志参数。
pub const HELPER_APPLY_FLAG: &str = "--apply-update";
/// helper 错误日志文件名。
pub const HELPER_LOG_FILE_NAME: &str = "update-helper.log";

/// helper 等待父进程退出的最长时间。
pub(super) const PARENT_EXIT_TIMEOUT: Duration = Duration::from_secs(60);
/// helper 等待父进程退出的轮询间隔。
pub(super) const PARENT_EXIT_POLL: Duration = Duration::from_millis(200);
/// 便携包解压后的最大字节数，防止 zip 炸弹。
pub(super) const MAX_PORTABLE_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Windows `CREATE_NO_WINDOW` 进程创建标志。
#[cfg(windows)]
pub(super) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 启动器自更新事务阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppUpdatePhase {
    Idle,
    Checking,
    Available,
    Downloading,
    Verifying,
    Ready,
    Applying,
    RestartPending,
    Failed,
}

/// 启动器发布的资产类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherAssetKind {
    SetupExe,
    PortableZip,
}

/// 启动器安装形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchInstallMode {
    Installer,
    Portable,
}

impl From<LaunchInstallMode> for LauncherAssetKind {
    fn from(mode: LaunchInstallMode) -> Self {
        match mode {
            LaunchInstallMode::Installer => LauncherAssetKind::SetupExe,
            LaunchInstallMode::Portable => LauncherAssetKind::PortableZip,
        }
    }
}

/// 持久化的启动器自更新状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppUpdateState {
    pub schema_version: u32,
    pub phase: AppUpdatePhase,
    pub current_version: String,
    pub target_version: Option<String>,
    pub asset_kind: Option<LauncherAssetKind>,
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
    pub expected_sha256: Option<String>,
    pub expected_size: Option<u64>,
    pub cache_path: Option<String>,
    pub downloaded_bytes: u64,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
    pub error: Option<String>,
    pub updated_at: Option<String>,
}

impl AppUpdateState {
    /// 构造初始 `Idle` 状态。
    pub fn initial(current_version: impl Into<String>) -> Self {
        Self {
            schema_version: UPDATE_STATE_SCHEMA_VERSION,
            phase: AppUpdatePhase::Idle,
            current_version: current_version.into(),
            target_version: None,
            asset_kind: None,
            asset_url: None,
            asset_name: None,
            expected_sha256: None,
            expected_size: None,
            cache_path: None,
            downloaded_bytes: 0,
            release_url: None,
            release_notes: None,
            error: None,
            updated_at: None,
        }
    }

    fn clear_plan(&mut self) {
        self.target_version = None;
        self.asset_kind = None;
        self.asset_url = None;
        self.asset_name = None;
        self.expected_sha256 = None;
        self.expected_size = None;
        self.cache_path = None;
        self.downloaded_bytes = 0;
        self.release_url = None;
        self.release_notes = None;
    }
}

/// 更新状态持久化事务。
///
/// 所有状态转换先校验合法性，再原子写盘；写盘失败时内存状态保持不变。
#[derive(Debug)]
pub struct UpdateTransaction {
    path: PathBuf,
    state: AppUpdateState,
}

impl UpdateTransaction {
    /// 从 `path` 加载状态；文件不存在时创建 `Idle` 初始状态（不立即写盘）。
    pub fn load_or_new(path: impl AsRef<Path>) -> Result<Self, ManagerError> {
        let path = path.as_ref().to_path_buf();
        let state = match fs::read(&path) {
            Ok(bytes) => {
                let state: AppUpdateState = serde_json::from_slice(&bytes).map_err(|error| {
                    ManagerError::Internal(format!(
                        "failed to parse update state {}: {error}",
                        path.display()
                    ))
                })?;
                if state.schema_version != UPDATE_STATE_SCHEMA_VERSION {
                    return Err(ManagerError::Internal(format!(
                        "unsupported update state schema version {} in {}",
                        state.schema_version,
                        path.display()
                    )));
                }
                let mut state = state;
                // helper 由旧版二进制执行；新版本启动后以当前二进制版本校正状态，
                // 避免把已经升级的进程仍按旧版本比较而重复提示更新。
                state.current_version = env!("CARGO_PKG_VERSION").to_string();
                state
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                AppUpdateState::initial(env!("CARGO_PKG_VERSION"))
            }
            Err(error) => {
                return Err(ManagerError::Internal(format!(
                    "failed to read update state {}: {error}",
                    path.display()
                )));
            }
        };
        Ok(Self { path, state })
    }

    /// 返回当前内存状态。
    pub fn state(&self) -> &AppUpdateState {
        &self.state
    }

    /// 返回持久化文件路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 进入检查阶段；允许从 `Idle` 或 `Failed` 重试。
    pub fn begin_check(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(
            &[AppUpdatePhase::Idle, AppUpdatePhase::Failed],
            "begin_check",
        )?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Checking;
        next.clear_plan();
        next.error = None;
        self.commit(next)
    }

    /// 标记发现可用更新并记录资产计划。
    pub fn mark_available(&mut self, plan: &LauncherUpdateAsset) -> Result<(), ManagerError> {
        self.mark_available_in_cache(plan, &crate::paths::cache_root())
    }

    /// 标记发现可用更新，并把下载缓存放在调用方指定的缓存根目录下。
    pub fn mark_available_in_cache(
        &mut self,
        plan: &LauncherUpdateAsset,
        cache_root: &Path,
    ) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Checking], "mark_available")?;
        validate_asset_file_name(&plan.name)?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Available;
        next.target_version = Some(plan.version.clone());
        next.asset_kind = Some(plan.kind);
        next.asset_url = Some(plan.url.clone());
        next.asset_name = Some(plan.name.clone());
        next.expected_sha256 = Some(plan.sha256.clone());
        next.expected_size = Some(plan.size);
        next.cache_path = Some(
            cache_root
                .join("updates")
                .join(&plan.name)
                .to_string_lossy()
                .replace('\\', "/"),
        );
        next.downloaded_bytes = 0;
        next.release_url = plan.release_url.clone();
        next.release_notes = plan.release_notes.clone();
        next.error = None;
        self.commit(next)
    }

    /// 进入下载阶段。
    pub fn begin_download(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Available], "begin_download")?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Downloading;
        next.downloaded_bytes = 0;
        next.error = None;
        self.commit(next)
    }

    /// 更新已下载字节数。
    pub fn update_download_progress(&mut self, downloaded_bytes: u64) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Downloading], "update_download_progress")?;
        if let Some(expected) = self.state.expected_size {
            if downloaded_bytes > expected {
                return Err(ManagerError::Internal(format!(
                    "downloaded bytes {downloaded_bytes} exceeds expected size {expected}"
                )));
            }
        }
        let mut next = self.state.clone();
        next.downloaded_bytes = downloaded_bytes;
        self.commit(next)
    }

    /// 进入校验阶段。
    pub fn begin_verify(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Downloading], "begin_verify")?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Verifying;
        self.commit(next)
    }

    /// 标记校验通过，更新可应用。
    pub fn mark_verified(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Verifying], "mark_verified")?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Ready;
        if let Some(expected) = next.expected_size {
            next.downloaded_bytes = expected;
        }
        self.commit(next)
    }

    /// 进入应用阶段。
    pub fn begin_apply(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Ready], "begin_apply")?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Applying;
        self.commit(next)
    }

    /// 标记 helper 已接管，等待重启完成。
    pub fn mark_restart_pending(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::Applying], "mark_restart_pending")?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::RestartPending;
        self.commit(next)
    }

    /// 记录失败信息；保留当前计划以便重试或展示。
    pub fn fail(&mut self, message: impl Into<String>) -> Result<(), ManagerError> {
        self.ensure_phase(
            &[
                AppUpdatePhase::Checking,
                AppUpdatePhase::Available,
                AppUpdatePhase::Downloading,
                AppUpdatePhase::Verifying,
                AppUpdatePhase::Ready,
                AppUpdatePhase::Applying,
                AppUpdatePhase::RestartPending,
                AppUpdatePhase::Failed,
            ],
            "fail",
        )?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Failed;
        next.error = Some(message.into());
        self.commit(next)
    }

    /// 标记 helper 已应用更新并重启，收敛回 `Idle` 并清空计划。
    pub fn mark_completed(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(&[AppUpdatePhase::RestartPending], "mark_completed")?;
        let mut next = self.state.clone();
        if let Some(target) = next.target_version.clone() {
            next.current_version = target;
        }
        next.phase = AppUpdatePhase::Idle;
        next.clear_plan();
        next.error = None;
        self.commit(next)
    }

    /// 重置回 `Idle` 并清空计划与错误；应用/重启阶段禁止重置。
    pub fn reset(&mut self) -> Result<(), ManagerError> {
        self.ensure_phase(
            &[
                AppUpdatePhase::Idle,
                AppUpdatePhase::Checking,
                AppUpdatePhase::Available,
                AppUpdatePhase::Downloading,
                AppUpdatePhase::Verifying,
                AppUpdatePhase::Ready,
                AppUpdatePhase::Failed,
            ],
            "reset",
        )?;
        let mut next = self.state.clone();
        next.phase = AppUpdatePhase::Idle;
        next.clear_plan();
        next.error = None;
        self.commit(next)
    }

    fn ensure_phase(
        &self,
        allowed: &[AppUpdatePhase],
        operation: &str,
    ) -> Result<(), ManagerError> {
        if allowed.contains(&self.state.phase) {
            return Ok(());
        }
        Err(ManagerError::Internal(format!(
            "invalid update phase transition: {} cannot run in phase {:?}",
            operation, self.state.phase
        )))
    }

    fn commit(&mut self, mut next: AppUpdateState) -> Result<(), ManagerError> {
        next.schema_version = UPDATE_STATE_SCHEMA_VERSION;
        next.updated_at = Some(current_utc_rfc3339());
        write_state_atomic(&self.path, &next)?;
        self.state = next;
        Ok(())
    }
}

/// 更新状态默认路径（数据根目录下）。
pub fn update_state_path() -> PathBuf {
    crate::paths::data_root().join(UPDATE_STATE_FILE_NAME)
}

fn write_state_atomic(path: &Path, state: &AppUpdateState) -> Result<(), ManagerError> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|error| {
        ManagerError::Internal(format!("failed to serialize update state: {error}"))
    })?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| UPDATE_STATE_FILE_NAME.to_string());
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp_path = parent.join(format!(".{file_name}.tmp-{}-{seq}", std::process::id()));
    let result = (|| -> Result<(), std::io::Error> {
        let mut file = fs::File::create(&temp_path)?;
        std::io::Write::write_all(&mut file, &bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temp_path);
        return Err(ManagerError::Internal(format!(
            "failed to persist update state {}: {error}",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn current_utc_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// 由便携标记决定安装形态；测试通过布尔注入避免访问真实文件系统。
pub fn detect_install_mode(portable_marker: bool) -> LaunchInstallMode {
    #[cfg(windows)]
    {
        if portable_marker {
            LaunchInstallMode::Portable
        } else {
            LaunchInstallMode::Installer
        }
    }
    #[cfg(not(windows))]
    {
        let _ = portable_marker;
        LaunchInstallMode::Portable
    }
}

/// 选中的启动器发布资产。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherUpdateAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// 去掉 `v`/`V` 前缀的版本号。
    pub version: String,
    pub kind: LauncherAssetKind,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
}

/// 从 GitHub Release 中选出当前平台对应形态的启动器资产。
///
/// Windows 便携版为 `.zip`，Linux/macOS 便携版为 `.tar.xz`；安装版仅 Windows 支持。
pub fn select_launcher_asset(
    release: &GitHubReleaseResponse,
    mode: LaunchInstallMode,
) -> Result<LauncherUpdateAsset, ManagerError> {
    let kind: LauncherAssetKind = mode.into();
    let portable_suffix = portable::current_portable_asset_suffix();
    let matches_kind = |asset: &GitHubReleaseAsset| match kind {
        LauncherAssetKind::PortableZip => {
            asset.name.starts_with("ddnet-launcher-")
                && portable_suffix
                    .as_ref()
                    .is_some_and(|suffix| asset.name.ends_with(&format!("-{suffix}")))
        }
        LauncherAssetKind::SetupExe => {
            cfg!(windows)
                && asset.name.starts_with("ddnet-launcher-")
                && asset.name.ends_with("-windows-x64-setup.exe")
        }
    };

    let candidates: Vec<&GitHubReleaseAsset> =
        release.assets.iter().filter(|a| matches_kind(a)).collect();
    if candidates.is_empty() {
        return Err(ManagerError::NotFound(format!(
            "no matching launcher asset for {:?} in release {}",
            kind, release.tag_name
        )));
    }

    let mut missing_digest = false;
    for asset in candidates {
        match asset.digest.as_deref().and_then(parse_sha256_digest) {
            Some(sha256) => {
                let version = release
                    .tag_name
                    .trim()
                    .trim_start_matches(['v', 'V'])
                    .to_string();
                return Ok(LauncherUpdateAsset {
                    name: asset.name.clone(),
                    url: asset.browser_download_url.clone(),
                    size: asset.size,
                    sha256,
                    version,
                    kind,
                    release_url: Some(release.html_url.clone()),
                    release_notes: release.body.clone(),
                });
            }
            None => missing_digest = true,
        }
    }

    let names = release
        .assets
        .iter()
        .filter(|a| matches_kind(a))
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if missing_digest {
        Err(ManagerError::Sha256Missing(format!(
            "launcher asset digest (sha256) missing for: {names}"
        )))
    } else {
        Err(ManagerError::NotFound(format!(
            "no matching launcher asset for {:?} in release {}",
            kind, release.tag_name
        )))
    }
}

fn parse_sha256_digest(input: &str) -> Option<String> {
    let value = input.trim();
    let digest = value.strip_prefix("sha256:").unwrap_or(value);
    if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(digest.to_ascii_lowercase())
    } else {
        None
    }
}

fn validate_asset_file_name(name: &str) -> Result<(), ManagerError> {
    let trimmed = name.trim();
    let reserved = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    let is_reserved = matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (reserved.len() == 4
            && (reserved.starts_with("COM") || reserved.starts_with("LPT"))
            && reserved.as_bytes()[3].is_ascii_digit()
            && reserved.as_bytes()[3] != b'0');
    if trimmed.is_empty()
        || trimmed != name
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
        || name.chars().any(char::is_control)
        || is_reserved
        || name == "."
        || name == ".."
    {
        return Err(ManagerError::Internal(format!(
            "unsafe launcher asset file name: {name}"
        )));
    }
    Ok(())
}

/// 构造 Inno Setup 静默安装参数。
pub fn build_setup_args(install_dir: &Path) -> Vec<String> {
    build_setup_args_for_scope(install_dir, false)
}

/// 构造 Inno Setup 静默安装参数；每机器安装（Program Files）附加 `/ALLUSERS`。
pub fn build_setup_args_for_scope(install_dir: &Path, all_users: bool) -> Vec<String> {
    let mut args = vec![
        "/VERYSILENT".to_string(),
        "/SUPPRESSMSGBOXES".to_string(),
        "/NORESTART".to_string(),
        "/NOICONS".to_string(),
        format!("/DIR={}", install_dir.display()),
    ];
    if all_users {
        args.push("/ALLUSERS".to_string());
    }
    args
}

#[cfg(test)]
#[path = "test/app_update.rs"]
mod tests;
