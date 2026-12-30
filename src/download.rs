//! 下载任务管理器、安装包类型识别与下载入口。
//!
//! 模块组织：
//! - 当前文件：[`DownloadManager`] 状态容器、[`PackageKind`] 枚举、下载任务构造
//!   与自动安装前置守卫。
//! - [`verify`]：缓存文件 SHA-256 校验、恢复摘要构建。
//! - [`extract`]：zip / tar.xz / dmg / 7z 安全解压到 staging。
//! - [`net`]：下载 URL 校验、HTTP 重定向跟随、流式写入与缓存清理。
//! - [`install`]：客户端目录替换、回滚与残留清理。

use crate::error::ManagerError;
use crate::models::{ClientUpdateCheck, DownloadJob, DownloadJobStatus};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

/// 压缩包安全解压到 staging 目录。
pub mod extract;
/// 客户端安装、回滚和残留目录清理。
pub mod install;
/// 下载 URL 校验、HTTP 请求与流式写入。
pub mod net;
/// 多源竞速测速模块（HEAD 淘汰 + Range 测吞吐）。
pub mod race;
/// 缓存文件校验与恢复摘要构建。
pub mod verify;

// 重导出公共入口，让旧调用路径 `crate::download::verify_downloaded_file` 等保持有效。
// 标记为 doc(hidden)，因为这些项的实现与文档已在子模块中提供，rustdoc 不必重复列出。
/// 解压相关入口（zip / tar.xz / dmg / 7z）。
#[doc(hidden)]
pub use extract::{
    extract_7z_to_staging, extract_package_to_staging, extract_zip_to_staging,
    find_staged_client_dir,
};
/// 网络下载入口（流式写入、缓存清理）。
#[doc(hidden)]
pub use net::{cleanup_expired_cache_files, download_asset_to_file};
/// 缓存校验与恢复入口。
#[doc(hidden)]
pub use verify::{
    build_download_job_recovery, compute_file_sha256_hex, sha256_hex, verify_downloaded_file,
    DownloadJobRecoveryDecision,
};

/// 测试辅助：暴露 net 内部 URL 校验，让旧测试路径继续可用。
#[cfg(test)]
pub(crate) use net::validate_download_url;

/// 表示更新资产的安装包类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    /// zip 压缩包，当前支持自动解压安装。
    Zip,
    /// Linux tar.xz 压缩包，支持进入 Manager-owned 解包安装闭环。
    TarXz,
    /// macOS dmg 镜像包，仅在 macOS hdiutil 可用时支持自动安装。
    Dmg,
    /// 7z 压缩包，支持安全解压到 staging。
    SevenZip,
    /// Windows Setup 静默安装器（当前仅 QmClient Setup 形态使用）。
    SetupExe,
    /// 未识别后缀，保守禁止自动安装。
    Unknown,
}

impl PackageKind {
    /// 返回安装包类型用于持久化和诊断的稳定名称。
    pub fn as_str(self) -> &'static str {
        match self {
            PackageKind::Zip => "zip",
            PackageKind::TarXz => "tar.xz",
            PackageKind::Dmg => "dmg",
            PackageKind::SevenZip => "7z",
            PackageKind::SetupExe => "setup-exe",
            PackageKind::Unknown => "unknown",
        }
    }

    fn cache_suffix(self) -> &'static str {
        match self {
            PackageKind::Zip => ".zip",
            PackageKind::TarXz => ".tar.xz",
            PackageKind::Dmg => ".dmg",
            PackageKind::SevenZip => ".7z",
            PackageKind::SetupExe => ".exe",
            PackageKind::Unknown => ".download",
        }
    }
}

/// 表示一次下载文件写入请求。
pub struct DownloadFileRequest<'a> {
    /// 资产下载地址（权威原始 GitHub URL，由更新发现层产出）。
    pub asset_url: &'a str,
    /// 缓存文件路径。
    pub cache_path: &'a std::path::Path,
    /// manifest 中声明的期望大小。
    pub expected_size: u64,
    /// 用户配置的网络路由（本地代理）；为空表示直连。
    pub route: Option<&'a crate::models::NetworkRouteConfig>,
    /// 竞速候选 URL 列表（含原始 URL + 反代 URL）。空或仅含原始 URL 时退化为单源直连。
    pub candidate_urls: &'a [String],
    /// 用户显式信任的额外下载 host（如公共反代域名），补充基线白名单。
    pub extra_hosts: &'a [String],
}

/// 管理当前进程内的下载任务状态。
///
/// `jobs` 维护活跃任务快照，`cancellers` 为每个任务附带一个
/// [`CancellationToken`]，让 [`net::download_asset_to_file`] 能在 chunk
/// 之间即时感知取消，而不必等到下一个 chunk 边界。
#[derive(Clone, Default)]
pub struct DownloadManager {
    jobs: Arc<Mutex<HashMap<String, DownloadJob>>>,
    cancellers: Arc<Mutex<HashMap<String, CancellationToken>>>,
    verifying: Arc<Mutex<HashSet<String>>>,
}

/// 同时活跃下载任务的上限，防止带宽或连接资源耗尽。
const MAX_CONCURRENT_DOWNLOADS: usize = 3;

impl DownloadManager {
    /// 插入新的下载任务，若活跃下载数已达上限则拒绝。
    pub fn insert(&self, job: DownloadJob) -> Result<(), ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let active_count = jobs
            .values()
            .filter(|job| {
                matches!(
                    job.status,
                    DownloadJobStatus::Downloading | DownloadJobStatus::Pending
                )
            })
            .count();
        if active_count >= MAX_CONCURRENT_DOWNLOADS {
            return Err(ManagerError::Internal(format!(
                "concurrent download limit reached ({MAX_CONCURRENT_DOWNLOADS}); wait for an active download to finish"
            )));
        }
        self.cancellers
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?
            .insert(job.id.clone(), CancellationToken::new());
        jobs.insert(job.id.clone(), job);
        Ok(())
    }

    /// 查找同一客户端与渠道下真正在途的任务（下载中/待校验/安装中），避免重复启动。
    pub fn find_active_update_job(
        &self,
        client_installation_id: &str,
        channel: &str,
    ) -> Result<Option<DownloadJob>, ManagerError> {
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        Ok(jobs
            .values()
            .filter(|job| {
                job.client_installation_id == client_installation_id
                    && job.channel == channel
                    && matches!(
                        job.status,
                        DownloadJobStatus::Pending
                            | DownloadJobStatus::Downloading
                            | DownloadJobStatus::Installing
                    )
            })
            .max_by(|left, right| left.id.cmp(&right.id))
            .cloned())
    }

    /// 查找与本次更新资产完全一致的已校验任务，避免重复下载同一版本。
    pub fn find_verified_update_job(
        &self,
        candidate: &DownloadJob,
    ) -> Result<Option<DownloadJob>, ManagerError> {
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        Ok(jobs
            .values()
            .filter(|job| {
                job.status == DownloadJobStatus::Verified
                    && job.client_installation_id == candidate.client_installation_id
                    && job.channel == candidate.channel
                    && job.version == candidate.version
                    && job.asset_url == candidate.asset_url
                    && job.sha256 == candidate.sha256
            })
            .max_by(|left, right| left.id.cmp(&right.id))
            .cloned())
    }

    /// 读取指定下载任务。
    pub fn get(&self, job_id: &str) -> Result<Option<DownloadJob>, ManagerError> {
        Ok(self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?
            .get(job_id)
            .cloned())
    }

    /// 更新指定下载任务。
    pub fn update<F>(&self, job_id: &str, update: F) -> Result<DownloadJob, ManagerError>
    where
        F: FnOnce(&mut DownloadJob),
    {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let job = jobs
            .get_mut(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        update(job);
        Ok(job.clone())
    }

    /// 标记下载任务已取消，并触发对应的 [`CancellationToken`]。
    ///
    /// 仅允许取消尚未完成下载的活跃任务；进入校验/安装/完成状态后拒绝取消，
    /// 避免与安装事务并发修改同一任务状态。
    pub fn cancel(&self, job_id: &str) -> Result<DownloadJob, ManagerError> {
        // 统一锁顺序：jobs → verifying，确保“开始校验”和“取消”互斥。
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let verifying = self
            .verifying
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        if verifying.contains(job_id) {
            return Err(ManagerError::Internal(
                "download job is verifying checksum; wait for verification to finish".to_string(),
            ));
        }
        let job = jobs
            .get_mut(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        if !matches!(
            job.status,
            DownloadJobStatus::Pending | DownloadJobStatus::Downloading
        ) {
            return Err(ManagerError::Internal(format!(
                "download job cannot be cancelled in status {:?}",
                job.status
            )));
        }
        job.status = DownloadJobStatus::Canceled;
        let canceled = job.clone();
        drop(verifying);
        drop(jobs);
        if let Ok(cancellers) = self.cancellers.lock() {
            if let Some(token) = cancellers.get(job_id) {
                token.cancel();
            }
        }
        Ok(canceled)
    }

    /// 原子地把任务从 `Verified`/`Failed` 切换为 `Installing`。
    ///
    /// 返回 `(previous, installing)`；并发的第二个调用会因状态不再是可安装状态而失败。
    pub fn begin_install(&self, job_id: &str) -> Result<(DownloadJob, DownloadJob), ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let job = jobs
            .get_mut(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        if !matches!(
            job.status,
            DownloadJobStatus::Verified | DownloadJobStatus::Failed
        ) {
            return Err(ManagerError::Internal(format!(
                "download job must be verified before install: {:?}",
                job.status
            )));
        }
        let previous = job.clone();
        job.status = DownloadJobStatus::Installing;
        Ok((previous, job.clone()))
    }

    /// 在状态持久化失败时把任务恢复为切换前的快照。
    pub fn restore_job(&self, job_id: &str, previous: DownloadJob) -> Result<(), ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        jobs.insert(job_id.to_string(), previous);
        Ok(())
    }

    /// 是否存在进行中的下载、校验或安装任务。
    ///
    /// 用于在恢复备份、清理缓存等会触碰缓存或持久化快照的操作前拒绝并发执行。
    pub fn has_active_operations(&self) -> Result<bool, ManagerError> {
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        Ok(jobs.values().any(|job| {
            matches!(
                job.status,
                DownloadJobStatus::Pending
                    | DownloadJobStatus::Downloading
                    | DownloadJobStatus::Installing
            )
        }))
    }

    /// 清空内存中的全部下载任务快照。
    ///
    /// 仅在确认没有进行中的任务时调用（例如从备份恢复后重新从注册表加载恢复项）。
    pub fn clear_all(&self) -> Result<(), ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let mut verifying = self
            .verifying
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        jobs.clear();
        verifying.clear();
        drop(verifying);
        drop(jobs);
        self.cancellers
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?
            .clear();
        Ok(())
    }

    /// 原子进入哈希校验阶段：任务已取消时返回 `false`，此阶段拒绝取消。
    pub fn begin_verifying(&self, job_id: &str) -> Result<bool, ManagerError> {
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let job = jobs
            .get(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        if job.status == DownloadJobStatus::Canceled {
            return Ok(false);
        }
        if !matches!(
            job.status,
            DownloadJobStatus::Pending | DownloadJobStatus::Downloading
        ) {
            return Err(ManagerError::Internal(format!(
                "download job cannot start verification in status {:?}",
                job.status
            )));
        }
        let mut verifying = self
            .verifying
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        verifying.insert(job_id.to_string());
        Ok(true)
    }

    /// 原子完成校验并把任务切到 `Verified`；若期间被取消则返回 `None`。
    pub fn complete_verification_verified(
        &self,
        job_id: &str,
    ) -> Result<Option<DownloadJob>, ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let mut verifying = self
            .verifying
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let job = jobs
            .get_mut(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        verifying.remove(job_id);
        if job.status == DownloadJobStatus::Canceled {
            return Ok(None);
        }
        job.status = DownloadJobStatus::Verified;
        job.downloaded_bytes = job.size;
        job.error = None;
        Ok(Some(job.clone()))
    }

    /// 原子把未取消任务切到 `Failed` 并清除校验标记；已取消时返回 `None`。
    pub fn fail_download_job(
        &self,
        job_id: &str,
        error: &str,
    ) -> Result<Option<DownloadJob>, ManagerError> {
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let mut verifying = self
            .verifying
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?;
        let job = jobs
            .get_mut(job_id)
            .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
        verifying.remove(job_id);
        if job.status == DownloadJobStatus::Canceled {
            return Ok(None);
        }
        job.status = DownloadJobStatus::Failed;
        job.error = Some(error.to_string());
        Ok(Some(job.clone()))
    }

    /// 从内存状态移除任务并释放对应取消令牌。
    pub fn remove(&self, job_id: &str) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(job_id);
        }
        if let Ok(mut cancellers) = self.cancellers.lock() {
            cancellers.remove(job_id);
        }
        if let Ok(mut verifying) = self.verifying.lock() {
            verifying.remove(job_id);
        }
    }

    /// 克隆指定下载任务的取消令牌，供后台下载任务在 `select!` 中监听。
    pub fn cancel_token_clone(&self, job_id: &str) -> Option<CancellationToken> {
        self.cancellers
            .lock()
            .ok()
            .and_then(|cancellers| cancellers.get(job_id).cloned())
    }

    /// 从注册表恢复上次退出时未完成的下载任务。
    ///
    /// 将 `Downloading` 和 `Installing` 状态转为 `Failed`（进程崩溃后这些状态不可信），
    /// 将恢复后的任务全部载入内存管理器，使前端能感知并展示可重试/可安装的恢复项。
    ///
    /// 恢复任务绕过并发下载数上限，因为恢复的任务不会立即开始下载。
    pub fn recover_from_registry(
        &self,
        registry: &crate::registry::ClientRegistry,
    ) -> Result<Vec<DownloadJob>, crate::error::ManagerError> {
        let persisted = registry.list_download_jobs(None)?;
        let mut recovered = Vec::new();
        for mut job in persisted {
            let needs_recovery = matches!(
                job.status,
                DownloadJobStatus::Downloading
                    | DownloadJobStatus::Installing
                    | DownloadJobStatus::Pending
            );
            if needs_recovery {
                job.status = DownloadJobStatus::Failed;
                job.error =
                    Some("application exited before download or install completed".to_string());
                registry.upsert_download_job(&job)?;
            }
            self.insert_bypass_limit(job.clone())?;
            recovered.push(job);
        }
        Ok(recovered)
    }

    /// 插入任务到内存状态，绕过并发下载数上限。
    ///
    /// 仅用于从注册表恢复已持久化的任务或测试场景；新发起的下载必须通过
    /// [`insert`](Self::insert) 方法接受并发限制检查。同时为恢复的任务附带一个
    /// 新的 [`CancellationToken`]，避免后续 cancel 时找不到令牌。
    pub fn insert_bypass_limit(&self, job: DownloadJob) -> Result<(), ManagerError> {
        self.cancellers
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?
            .entry(job.id.clone())
            .or_insert_with(CancellationToken::new);
        self.jobs
            .lock()
            .map_err(|_| ManagerError::Internal("download job state is poisoned".to_string()))?
            .insert(job.id.clone(), job);
        Ok(())
    }
}

/// 基于更新请求和下载目录创建下载任务模型。
pub fn create_download_job(
    client_installation_id: &str,
    update: &ClientUpdateCheck,
    downloads_dir: &std::path::Path,
) -> DownloadJob {
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos();
    let id = format!("download-{now}");
    // 缓存文件名由客户端/版本/摘要确定，进程重启后重试同一资产可命中残留 `.part` 续传。
    let cache_key = format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}",
        client_installation_id, update.latest_version, update.asset.sha256, update.asset.asset_url
    );
    let digest = verify::sha256_hex(cache_key.as_bytes());
    let cache_path = downloads_dir.join(format!(
        "download-{}{}",
        &digest[..24],
        package_kind_for_asset_url(&update.asset.asset_url).cache_suffix()
    ));
    DownloadJob {
        id,
        client_installation_id: client_installation_id.to_string(),
        client_id: update.client_id.clone(),
        channel: update.channel.clone(),
        version: update.latest_version.clone(),
        asset_url: update.asset.asset_url.clone(),
        sha256: update.asset.sha256.clone(),
        size: update.asset.size,
        status: DownloadJobStatus::Pending,
        downloaded_bytes: 0,
        cache_path: net::normalize_path(&cache_path),
        error: None,
    }
}

/// 根据下载资产 URL 推断安装包类型。
pub fn package_kind_for_asset_url(asset_url: &str) -> PackageKind {
    let asset_url = asset_url.to_ascii_lowercase();
    if asset_url.ends_with(".tar.xz") {
        PackageKind::TarXz
    } else if asset_url.ends_with(".dmg") {
        PackageKind::Dmg
    } else if asset_url.ends_with(".zip") {
        PackageKind::Zip
    } else if asset_url.ends_with(".7z") {
        PackageKind::SevenZip
    } else if asset_url.ends_with(".exe") {
        PackageKind::SetupExe
    } else {
        PackageKind::Unknown
    }
}

/// 校验当前自动安装链路是否支持该安装包类型。
pub fn auto_install_guard(package_kind: PackageKind) -> Result<(), ManagerError> {
    match package_kind {
        PackageKind::Zip
        | PackageKind::TarXz
        | PackageKind::Dmg
        | PackageKind::SevenZip
        | PackageKind::SetupExe => Ok(()),
        PackageKind::Unknown => Err(ManagerError::Internal(
            "automatic install only supports .zip, .tar.xz, .dmg, .7z, and QmClient Setup packages; unknown package type requires manual install"
                .to_string(),
        )),
    }
}

#[cfg(test)]
#[path = "test/download.rs"]
mod tests;
