//! 更新下载服务：下载任务状态、进度事件、校验与恢复摘要。

use super::events::{AppEvent, EventBus};
use super::Backend;
use crate::download::verify::VerifyProgressSink;
use crate::download::DownloadManager;
use crate::error::ManagerError;
use crate::models::{
    CheckClientUpdateRequest, DownloadJob, DownloadJobRecovery, DownloadJobStatus,
    NetworkRouteConfig, StartUpdateDownloadRequest, UpdateAction,
};
use crate::registry::ClientRegistry;
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

/// 本地 smoke 结果路径环境变量名。
pub(crate) const LOCAL_SMOKE_RESULT_PATH_ENV: &str = "DDNET_MANAGER_LOCAL_SMOKE_RESULT_PATH";
/// 下载进度节流最小时间间隔（毫秒）。
const DOWNLOAD_EMIT_MIN_INTERVAL_MS: u64 = 100;
/// 下载进度节流最小百分比变化。
const DOWNLOAD_EMIT_MIN_PROGRESS_PERCENT: u64 = 1;

/// 把校验进度转发为应用事件（100ms 节流）。
struct BackendVerifySink {
    events: EventBus,
    client_installation_id: String,
    last_emit_at: std::sync::Mutex<Option<std::time::Instant>>,
}

impl BackendVerifySink {
    fn new(events: EventBus, client_installation_id: String) -> Self {
        Self {
            events,
            client_installation_id,
            last_emit_at: std::sync::Mutex::new(None),
        }
    }
}

impl VerifyProgressSink for BackendVerifySink {
    fn emit(&self, bytes_read: u64, total: u64) {
        let now = std::time::Instant::now();
        let should_emit = self
            .last_emit_at
            .lock()
            .map(|mut last| {
                let emit = last
                    .map(|at| now.duration_since(at) >= std::time::Duration::from_millis(100))
                    .unwrap_or(true);
                if emit {
                    *last = Some(now);
                }
                emit
            })
            .unwrap_or(true);
        if !should_emit {
            return;
        }
        self.events.emit(AppEvent::VerifyProgress {
            client_installation_id: self.client_installation_id.clone(),
            bytes_read,
            total,
        });
    }
}

/// 下载启动在途锁守卫：Drop 时释放客户端+渠道键并唤醒等待者。
struct DownloadStartGuard {
    starts: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    notify: std::sync::Arc<tokio::sync::Notify>,
    key: String,
}

impl Drop for DownloadStartGuard {
    fn drop(&mut self) {
        if let Ok(mut starts) = self.starts.lock() {
            starts.remove(&self.key);
        }
        self.notify.notify_one();
    }
}

/// 占用一个客户端+渠道的下载启动槽位；槽位已被占用时返回冲突错误。
fn reserve_download_start(
    starts: &std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    notify: &std::sync::Arc<tokio::sync::Notify>,
    key: String,
) -> Result<DownloadStartGuard, ManagerError> {
    let mut guard = starts
        .lock()
        .map_err(|_| ManagerError::Internal("download start state is poisoned".to_string()))?;
    if !guard.insert(key.clone()) {
        return Err(ManagerError::Internal(
            "该客户端的更新下载已在启动中，请稍候。".to_string(),
        ));
    }
    drop(guard);
    Ok(DownloadStartGuard {
        starts: std::sync::Arc::clone(starts),
        notify: std::sync::Arc::clone(notify),
        key,
    })
}

/// 下载任务后台运行时上下文。
struct DownloadTaskRuntime {
    events: EventBus,
    manager: DownloadManager,
    registry: ClientRegistry,
    job: DownloadJob,
    route: Option<NetworkRouteConfig>,
    mirror_prefixes: Vec<String>,
    extra_hosts: Vec<String>,
    cancel_token: Option<CancellationToken>,
}

/// 准备阶段的下载请求结果。
struct PreparedUpdateDownload {
    job: DownloadJob,
    route: Option<NetworkRouteConfig>,
}

impl Backend {
    /// 创建下载任务并在后台下载 + 校验更新包。
    pub async fn start_update_download(
        &self,
        request: StartUpdateDownloadRequest,
    ) -> Result<DownloadJob, ManagerError> {
        self.ensure_storage_idle()?;
        self.ensure_launcher_update_idle()?;
        let client_installation_id = request.client_installation_id.clone();
        let channel = request.channel.clone();
        // 用客户端+渠道作为在途锁键，覆盖 prepare（网络检查）阶段的重复点击。
        let start_key = format!("{client_installation_id}\u{1f}{channel}");
        let _start_guard = loop {
            match reserve_download_start(
                &self.download_starts,
                &self.download_start_notify,
                start_key.clone(),
            ) {
                Ok(guard) => break guard,
                Err(_) => {
                    // 另一请求正在 prepare：优先返回它已创建的在途任务，否则等待其完成。
                    if let Some(existing) = self
                        .manager
                        .find_active_update_job(&client_installation_id, &channel)?
                    {
                        return Ok(existing);
                    }
                    tokio::select! {
                        _ = self.download_start_notify.notified() => {}
                        _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
                    }
                }
            }
        };
        // 若已有在途任务，直接返回现有任务让 UI 聚焦，而不是创建孤儿任务。
        if let Some(existing) = self
            .manager
            .find_active_update_job(&client_installation_id, &channel)?
        {
            return Ok(existing);
        }
        let prepared = self.prepare_update_download_job(request).await?;
        let settings = self.registry.load_app_settings().unwrap_or_default();
        let mirror_prefixes = crate::mirror::resolve_prefixes(&settings.mirror_prefixes);
        let mut extra_hosts = settings.extra_trusted_hosts.clone();
        for host in crate::mirror::extract_mirror_hosts(&mirror_prefixes) {
            if !extra_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                extra_hosts.push(host);
            }
        }
        let job = prepared.job;
        if let Some(existing) = self
            .manager
            .find_active_update_job(&client_installation_id, &channel)?
        {
            return Ok(existing);
        }
        // 只有版本、资产地址与 sha256 全匹配的 Verified 任务才复用；旧版本不再阻塞新版本下载。
        if let Some(existing) = self.manager.find_verified_update_job(&job)? {
            return Ok(existing);
        }
        self.manager.insert(job.clone())?;
        if let Err(error) = self.registry.upsert_download_job(&job) {
            self.manager.remove(&job.id);
            return Err(error);
        }
        spawn_download_task(DownloadTaskRuntime {
            events: self.events.clone(),
            manager: self.manager.clone(),
            registry: self.registry.clone(),
            job: job.clone(),
            route: prepared.route,
            mirror_prefixes,
            extra_hosts,
            cancel_token: self.manager.cancel_token_clone(&job.id),
        });
        Ok(job)
    }

    async fn prepare_update_download_job(
        &self,
        request: StartUpdateDownloadRequest,
    ) -> Result<PreparedUpdateDownload, ManagerError> {
        let client_installation_id = request.client_installation_id.clone();
        let network_route = match request.network_route.clone() {
            Some(route) => Some(route),
            None => crate::network_route::auto_select_route(None).await,
        };
        let client = self
            .registry
            .list_client_installations()?
            .into_iter()
            .find(|client| client.id == client_installation_id)
            .ok_or_else(|| {
                ManagerError::NotFound(format!(
                    "client installation not found: {client_installation_id}"
                ))
            })?;
        let update_request = CheckClientUpdateRequest {
            client_id: client.client_id.clone(),
            client_installation_id: Some(client.id.clone()),
            channel: request.channel,
            manifest_url: request.manifest_url,
            platform: request.platform,
            network_route: network_route.clone(),
            use_manifest_source: request.use_manifest_source,
        };
        let preferred_asset = super::preferred_asset_for_installation(&client);
        let update = crate::update_source::check_client_update_with_preference(
            &update_request,
            client.version,
            Some(&self.cache_dir),
            preferred_asset,
        )
        .await?;
        if update.action != UpdateAction::Download {
            return Err(ManagerError::Internal(
                update.message.clone().unwrap_or_else(|| {
                    "update source does not provide a downloadable asset".to_string()
                }),
            ));
        }
        let downloads_dir = self.cache_dir.join("downloads");
        let mut job =
            crate::download::create_download_job(&client_installation_id, &update, &downloads_dir);
        job.status = DownloadJobStatus::Downloading;
        Ok(PreparedUpdateDownload {
            job,
            route: network_route,
        })
    }

    /// 取消下载任务。
    pub fn cancel_download(&self, job_id: &str) -> Result<DownloadJob, ManagerError> {
        let job = self.manager.cancel(job_id)?;
        self.registry.upsert_download_job(&job)?;
        Ok(job)
    }

    /// 查询下载任务状态。
    pub fn get_download_job(&self, job_id: &str) -> Result<Option<DownloadJob>, ManagerError> {
        load_download_job_snapshot(&self.manager, &self.registry, job_id)
    }

    /// 列出可恢复的下载任务摘要。
    pub fn list_download_job_recoveries(
        &self,
        client_installation_id: Option<&str>,
    ) -> Result<Vec<DownloadJobRecovery>, ManagerError> {
        list_download_job_recoveries_from_registry(&self.registry, client_installation_id)
    }

    /// 写入本地 smoke 验收结果（仅在环境变量开启时可用）。
    pub fn report_local_smoke_result(
        &self,
        result: &crate::models::LocalSmokeResultReport,
    ) -> Result<(), ManagerError> {
        write_local_smoke_result_report(result)
    }
}

/// 在后台启动下载任务。
fn spawn_download_task(runtime: DownloadTaskRuntime) {
    tokio::spawn(async move {
        let result = run_download_loop(&runtime).await;
        handle_download_result(&runtime, result);
    });
}

/// 下载进度节流：100ms 时间窗或 1% 进度变化。
pub(crate) struct DownloadThrottle {
    last_emit_at: std::time::Instant,
    last_emit_bytes: u64,
    total: u64,
}

impl DownloadThrottle {
    /// 用文件总字节数构造。
    pub(crate) fn new(total: u64) -> Self {
        Self {
            last_emit_at: std::time::Instant::now(),
            last_emit_bytes: 0,
            total,
        }
    }

    /// 判断是否应写入进度并广播。
    pub(crate) fn should_emit(&mut self, downloaded_bytes: u64) -> bool {
        let now = std::time::Instant::now();
        let time_for_emit = now.duration_since(self.last_emit_at)
            >= std::time::Duration::from_millis(DOWNLOAD_EMIT_MIN_INTERVAL_MS);
        let bytes_delta = downloaded_bytes.saturating_sub(self.last_emit_bytes);
        let progress_for_emit =
            self.total > 0 && bytes_delta * 100 / self.total >= DOWNLOAD_EMIT_MIN_PROGRESS_PERCENT;
        if time_for_emit || progress_for_emit {
            self.last_emit_at = now;
            self.last_emit_bytes = downloaded_bytes;
            true
        } else {
            false
        }
    }
}

/// 下载并校验，进度实时写入内存与注册表。
async fn run_download_loop(runtime: &DownloadTaskRuntime) -> Result<(), ManagerError> {
    let mut throttle = DownloadThrottle::new(runtime.job.size);
    let candidate_urls =
        crate::mirror::build_candidate_urls(&runtime.job.asset_url, &runtime.mirror_prefixes);
    let result = crate::download::download_asset_to_file(
        crate::download::DownloadFileRequest {
            asset_url: &runtime.job.asset_url,
            cache_path: Path::new(&runtime.job.cache_path),
            expected_size: runtime.job.size,
            route: runtime.route.as_ref(),
            candidate_urls: &candidate_urls,
            extra_hosts: &runtime.extra_hosts,
        },
        runtime.cancel_token.clone(),
        |downloaded_bytes| {
            let Ok(job) = runtime.manager.update(&runtime.job.id, |job| {
                job.downloaded_bytes = downloaded_bytes;
            }) else {
                return false;
            };
            let keep_running = job.status != DownloadJobStatus::Canceled;
            if throttle.should_emit(downloaded_bytes) {
                persist_download_job_snapshot(&runtime.registry, &job);
                runtime.events.emit(AppEvent::DownloadProgress(job));
            }
            keep_running
        },
    )
    .await;
    result?;
    if !runtime.manager.begin_verifying(&runtime.job.id)? {
        let _ = std::fs::remove_file(&runtime.job.cache_path);
        return Err(ManagerError::Internal("download canceled".to_string()));
    }
    let sink = BackendVerifySink::new(
        runtime.events.clone(),
        runtime.job.client_installation_id.clone(),
    );
    verify_downloaded_file_with_runtime_progress(runtime, &sink)
}

/// 执行校验并保留 `verifying` 标记，直到成功/失败状态原子落定。
fn verify_downloaded_file_with_runtime_progress(
    runtime: &DownloadTaskRuntime,
    sink: &BackendVerifySink,
) -> Result<(), ManagerError> {
    crate::download::verify::verify_downloaded_file_with_progress(
        Path::new(&runtime.job.cache_path),
        &runtime.job.sha256,
        runtime.job.size,
        sink,
    )
}

/// 根据结果切换任务状态并广播事件。
fn handle_download_result(runtime: &DownloadTaskRuntime, result: Result<(), ManagerError>) {
    match result {
        Ok(()) => handle_download_success(runtime),
        Err(error) => handle_download_failure(runtime, error),
    }
}

/// 下载校验成功：切到 Verified 并广播最终进度与完成事件。
fn handle_download_success(runtime: &DownloadTaskRuntime) {
    let job_id = runtime.job.id.clone();
    let Ok(Some(job)) = runtime.manager.complete_verification_verified(&job_id) else {
        let _ = std::fs::remove_file(&runtime.job.cache_path);
        return;
    };
    if let Err(error) = persist_download_job_snapshot_result(&runtime.registry, &job) {
        if let Ok(Some(failed)) = runtime
            .manager
            .fail_download_job(&job_id, &error.to_string())
        {
            persist_download_job_snapshot(&runtime.registry, &failed);
            runtime.events.emit(AppEvent::DownloadFailed(failed));
        }
        return;
    }
    let mut final_progress = job.clone();
    final_progress.status = DownloadJobStatus::Downloading;
    runtime
        .events
        .emit(AppEvent::DownloadProgress(final_progress));
    runtime.events.emit(AppEvent::DownloadCompleted(job));
}

/// 下载失败：清理缓存并广播失败事件。
fn handle_download_failure(runtime: &DownloadTaskRuntime, error: ManagerError) {
    let job_id = runtime.job.id.clone();
    // 取消发生在缓存 finalize 之后时也要删除缓存，避免 UI 声称清理却留下文件。
    let _ = std::fs::remove_file(&runtime.job.cache_path);
    if let Ok(Some(job)) = runtime
        .manager
        .fail_download_job(&job_id, &error.to_string())
    {
        persist_download_job_snapshot(&runtime.registry, &job);
        runtime.events.emit(AppEvent::DownloadFailed(job));
    }
}

/// 返回调用方显式配置的 manifest 地址，未配置时返回错误。
pub(crate) fn required_manifest_url(input: Option<&str>) -> Result<&str, ManagerError> {
    input
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| ManagerError::Internal("manifest url is not configured".to_string()))
}

/// 请求是否必须显式提供 manifest URL。
pub(crate) fn request_requires_manifest_url(request: &CheckClientUpdateRequest) -> bool {
    request.use_manifest_source
}

/// 返回本地 smoke 结果路径。
pub(crate) fn required_local_smoke_result_path() -> Result<PathBuf, ManagerError> {
    std::env::var(LOCAL_SMOKE_RESULT_PATH_ENV)
        .ok()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            ManagerError::Internal("local smoke result path is not configured".to_string())
        })
}

/// 本地 smoke 结果写入临时路径。
pub(crate) fn local_smoke_result_temp_path(output_path: &Path) -> Result<PathBuf, ManagerError> {
    let file_name = output_path.file_name().ok_or_else(|| {
        ManagerError::Internal("local smoke result path must include a file name".to_string())
    })?;
    let mut temp_name = file_name.to_os_string();
    temp_name.push(".tmp");
    Ok(output_path.with_file_name(temp_name))
}

/// 写入本地 smoke 验收结果 JSON。
pub(crate) fn write_local_smoke_result_report(
    result: &crate::models::LocalSmokeResultReport,
) -> Result<(), ManagerError> {
    if !crate::local_smoke::is_local_smoke_enabled() {
        return Err(ManagerError::Internal(
            "local smoke reporting is not enabled".to_string(),
        ));
    }
    let output_path = required_local_smoke_result_path()?;
    if let Some(parent) = output_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create local smoke result dir: {error}"))
        })?;
    }
    let payload = serde_json::to_string_pretty(result).map_err(|error| {
        ManagerError::Internal(format!("failed to serialize local smoke result: {error}"))
    })?;
    let temp_path = local_smoke_result_temp_path(&output_path)?;
    std::fs::write(&temp_path, payload).map_err(|error| {
        let _ = std::fs::remove_file(&temp_path);
        ManagerError::Internal(format!("failed to write local smoke result: {error}"))
    })?;
    std::fs::rename(&temp_path, &output_path).map_err(|error| {
        let _ = std::fs::remove_file(&temp_path);
        ManagerError::Internal(format!("failed to replace local smoke result: {error}"))
    })
}

/// 写入下载任务快照（忽略错误）。
fn persist_download_job_snapshot(registry: &ClientRegistry, job: &DownloadJob) {
    let _ = registry.upsert_download_job(job);
}

/// 写入下载任务快照并返回错误。
fn persist_download_job_snapshot_result(
    registry: &ClientRegistry,
    job: &DownloadJob,
) -> Result<(), ManagerError> {
    registry.upsert_download_job(job)
}

/// 将下载任务切换为安装中状态。
pub(crate) fn enter_installing_snapshot(
    manager: &DownloadManager,
    registry: &ClientRegistry,
    job_id: &str,
) -> Result<DownloadJob, ManagerError> {
    let _ = manager
        .get(job_id)?
        .ok_or_else(|| ManagerError::NotFound(format!("download job not found: {job_id}")))?;
    let (previous, job) = manager.begin_install(job_id)?;
    if let Err(error) = registry.upsert_download_job(&job) {
        let restore_error = manager.restore_job(job_id, previous);
        if let Err(restore_error) = restore_error {
            return Err(ManagerError::Internal(format!(
                "{error}; failed to restore in-memory download job: {restore_error}"
            )));
        }
        return Err(error);
    }
    Ok(job)
}

/// 将下载任务切换为已完成状态。
pub(crate) fn complete_download_job_snapshot(
    manager: &DownloadManager,
    registry: &ClientRegistry,
    job_id: &str,
) -> Result<DownloadJob, ManagerError> {
    let job = manager.update(job_id, |job| {
        job.status = DownloadJobStatus::Completed;
        job.error = None;
    })?;
    registry.upsert_download_job(&job)?;
    Ok(job)
}

/// 从内存或注册表读取下载任务快照。
pub(crate) fn load_download_job_snapshot(
    manager: &DownloadManager,
    registry: &ClientRegistry,
    job_id: &str,
) -> Result<Option<DownloadJob>, ManagerError> {
    if let Some(job) = manager.get(job_id)? {
        return Ok(Some(job));
    }
    let Some(job) = registry.download_job_by_id(job_id)? else {
        return Ok(None);
    };
    manager.insert(job.clone())?;
    Ok(Some(job))
}

/// 从注册表列出下载恢复摘要。
pub(crate) fn list_download_job_recoveries_from_registry(
    registry: &ClientRegistry,
    client_installation_id: Option<&str>,
) -> Result<Vec<DownloadJobRecovery>, ManagerError> {
    registry
        .list_download_jobs(client_installation_id)?
        .into_iter()
        .filter(|job| {
            matches!(
                job.status,
                crate::models::DownloadJobStatus::Pending
                    | crate::models::DownloadJobStatus::Downloading
                    | crate::models::DownloadJobStatus::Installing
                    | crate::models::DownloadJobStatus::Verified
                    | crate::models::DownloadJobStatus::Failed
            )
        })
        .map(|job| crate::download::build_download_job_recovery(&job))
        .collect()
}

#[cfg(test)]
#[path = "../test/commands.rs"]
mod tests;

#[cfg(test)]
mod start_guard_tests {
    use super::*;

    #[test]
    fn start_guard_blocks_duplicate_until_released() {
        let starts = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
        let notify = std::sync::Arc::new(tokio::sync::Notify::new());
        let guard = reserve_download_start(&starts, &notify, "client\u{1f}stable".to_string())
            .expect("首次占用应成功");
        let error = reserve_download_start(&starts, &notify, "client\u{1f}stable".to_string())
            .err()
            .expect("重复占用应被拒绝");
        assert!(error.to_string().contains("已在启动中"));
        drop(guard);
        reserve_download_start(&starts, &notify, "client\u{1f}stable".to_string())
            .expect("释放后应可重新占用");
    }
}
