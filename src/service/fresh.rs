//! 首次运行准备客户端：查询 DDNet 官方最新版、下载、校验、解压并登记。

use super::events::{AppEvent, EventBus, PrepareProgress, PrepareStage};
use super::Backend;
use crate::download::verify::VerifyProgressSink;
use crate::error::ManagerError;
use crate::models::ClientInstallation;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// 准备任务取消状态。
#[derive(Default)]
pub struct PrepareCancelState(pub Mutex<Option<CancellationToken>>);

impl PrepareCancelState {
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

    /// 取消当前准备任务；没有任务时返回 `false`。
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

/// 校验阶段进度转发器。
struct PrepareVerifySink {
    events: EventBus,
    version: String,
    last_emit: Mutex<Option<Instant>>,
}

impl VerifyProgressSink for PrepareVerifySink {
    fn emit(&self, bytes_read: u64, total: u64) {
        let now = Instant::now();
        let should_emit = self
            .last_emit
            .lock()
            .map(|mut last| {
                let emit = last
                    .map(|at| now.duration_since(at) >= Duration::from_millis(100))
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
        let ratio = if total > 0 {
            (bytes_read as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        emit_prepare(
            &self.events,
            PrepareProgress {
                stage: PrepareStage::Verify,
                progress: 0.45 + ratio * 0.05,
                detail: format!("正在校验 DDNet {} 安装包…", self.version),
                done: false,
                canceled: false,
                error: None,
                client: None,
            },
        );
    }
}

/// 准备安装所需的路径与事件上下文。
struct PrepareContext<'a> {
    backend: &'a Backend,
    target_dir: &'a Path,
    cancel: CancellationToken,
    cache_file: PathBuf,
    staging_dir: PathBuf,
}

impl Backend {
    /// 取消正在进行的首次准备任务。
    pub fn cancel_prepare(&self) -> bool {
        self.prepare_cancel.cancel()
    }

    /// 下载并安装最新 DDNet 官方客户端到目标目录。
    ///
    /// 进度通过 [`AppEvent::PrepareProgress`] 广播；取消后等待下载/清理真正收尾
    /// 才发出取消事件。
    pub async fn install_latest_ddnet(
        &self,
        target_dir: &Path,
    ) -> Result<ClientInstallation, ManagerError> {
        let cancel = CancellationToken::new();
        self.prepare_cancel.set(cancel.clone());
        let timestamp = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
        let cache_file = self
            .cache_dir
            .join("prepare")
            .join(format!("ddnet-{timestamp}.bin"));
        let staging_dir = self
            .cache_dir
            .join("staging")
            .join(format!("prepare-{timestamp}"));
        let context = PrepareContext {
            backend: self,
            target_dir,
            cancel: cancel.clone(),
            cache_file,
            staging_dir,
        };
        let result = prepare_and_install(&context).await;
        self.prepare_cancel.clear();
        match result {
            Ok(client) => {
                let _ = std::fs::remove_dir_all(&context.staging_dir);
                let _ = std::fs::remove_file(&context.cache_file);
                emit_prepare(
                    &self.events,
                    PrepareProgress {
                        stage: PrepareStage::Finished,
                        progress: 1.0,
                        detail: "已就绪，进入主界面后就能启动。".to_string(),
                        done: true,
                        canceled: false,
                        error: None,
                        client: Some(client.clone()),
                    },
                );
                Ok(client)
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(&context.staging_dir);
                let _ = std::fs::remove_file(&context.cache_file);
                let canceled = cancel.is_cancelled();
                let detail = if canceled {
                    "已取消准备。".to_string()
                } else {
                    "没有准备好 DDNet，可以稍后重试。".to_string()
                };
                emit_prepare(
                    &self.events,
                    PrepareProgress {
                        stage: PrepareStage::Finished,
                        progress: 0.0,
                        detail,
                        done: true,
                        canceled,
                        error: (!canceled).then(|| friendly_error(&error)),
                        client: None,
                    },
                );
                Err(error)
            }
        }
    }
}

/// 执行准备流程主体。
async fn prepare_and_install(
    context: &PrepareContext<'_>,
) -> Result<ClientInstallation, ManagerError> {
    let backend = context.backend;
    ensure_target_dir_available(context.target_dir)?;
    emit_stage(
        backend,
        PrepareStage::QueryRelease,
        0.0,
        "正在查询 DDNet 最新版本…",
    );
    let settings = backend.load_settings().unwrap_or_default();
    let route = settings.network_route.clone();
    let asset = crate::ddnet_source::check_official_download(platform_id(), route.as_ref())
        .await?
        .ok_or_else(|| {
            ManagerError::Internal("没有找到适用于当前平台的 DDNet 官方下载".to_string())
        })?;
    emit_stage(
        backend,
        PrepareStage::QueryRelease,
        0.05,
        &format!("已找到 DDNet {}，准备下载…", asset.version),
    );
    ensure_not_canceled(&context.cancel)?;
    let mirror_prefixes = crate::mirror::resolve_prefixes(&settings.mirror_prefixes);
    let candidate_urls = crate::mirror::build_candidate_urls(&asset.asset_url, &mirror_prefixes);
    let mut extra_hosts = settings.extra_trusted_hosts.clone();
    for host in crate::mirror::extract_mirror_hosts(&mirror_prefixes) {
        if !extra_hosts
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&host))
        {
            extra_hosts.push(host);
        }
    }
    download_package(
        context,
        &asset,
        &candidate_urls,
        &extra_hosts,
        route.as_ref(),
    )
    .await?;
    verify_package(context, &asset).await?;
    extract_package(context, &asset).await?;
    finalize_package(context, &asset.version).await
}

/// 目标目录必须不存在或为空，避免误覆盖用户文件。
fn ensure_target_dir_available(target_dir: &Path) -> Result<(), ManagerError> {
    if !target_dir.exists() {
        return Ok(());
    }
    if !target_dir.is_dir() {
        return Err(ManagerError::Internal(
            "目标路径已存在且不是目录，请换一个目录。".to_string(),
        ));
    }
    let mut entries = std::fs::read_dir(target_dir)
        .map_err(|error| ManagerError::Internal(format!("无法读取目标目录：{error}")))?;
    if entries.next().is_some() {
        return Err(ManagerError::Internal(
            "目标目录已存在且非空，请换一个目录或改用「使用已有目录」。".to_string(),
        ));
    }
    std::fs::remove_dir(target_dir)
        .map_err(|error| ManagerError::Internal(format!("无法准备目标目录：{error}")))
}

/// 下载安装包，实时映射 0.05..0.45 进度。
async fn download_package(
    context: &PrepareContext<'_>,
    asset: &crate::ddnet_source::DdnetDownloadAsset,
    candidate_urls: &[String],
    extra_hosts: &[String],
    route: Option<&crate::models::NetworkRouteConfig>,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    ensure_stage_dir(context, cache_file)?;
    let events = context.backend.events.clone();
    let version = asset.version.clone();
    let expected_size = asset.size;
    let mut last_emit = Instant::now();
    let mut last_bytes: u64 = 0;
    let cancel = context.cancel.clone();
    let result = crate::download::download_asset_to_file(
        crate::download::DownloadFileRequest {
            asset_url: &asset.asset_url,
            cache_path: cache_file,
            expected_size,
            route,
            candidate_urls,
            extra_hosts,
        },
        Some(context.cancel.clone()),
        move |downloaded_bytes| {
            if cancel.is_cancelled() {
                return false;
            }
            let now = Instant::now();
            let percent_step = expected_size > 0
                && downloaded_bytes.saturating_sub(last_bytes) * 100 / expected_size >= 1;
            if now.duration_since(last_emit) >= Duration::from_millis(100) || percent_step {
                last_emit = now;
                last_bytes = downloaded_bytes;
                let ratio = if expected_size > 0 {
                    (downloaded_bytes as f32 / expected_size as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                emit_prepare(
                    &events,
                    PrepareProgress {
                        stage: PrepareStage::Download,
                        progress: 0.05 + ratio * 0.40,
                        detail: format!("正在下载 DDNet {version}…"),
                        done: false,
                        canceled: false,
                        error: None,
                        client: None,
                    },
                );
            }
            true
        },
    )
    .await;
    if let Err(error) = result {
        let _ = std::fs::remove_file(cache_file);
        return Err(error);
    }
    ensure_not_canceled(&context.cancel)?;
    Ok(())
}

/// 校验安装包，映射 0.45..0.50 进度。
async fn verify_package(
    context: &PrepareContext<'_>,
    asset: &crate::ddnet_source::DdnetDownloadAsset,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    emit_stage(
        context.backend,
        PrepareStage::Verify,
        0.45,
        "正在校验安装包…",
    );
    ensure_not_canceled(&context.cancel)?;
    let sink = PrepareVerifySink {
        events: context.backend.events.clone(),
        version: asset.version.clone(),
        last_emit: Mutex::new(None),
    };
    crate::download::verify::verify_downloaded_file_with_progress(
        cache_file,
        &asset.sha256,
        asset.size,
        &sink,
    )
    .map_err(|error| {
        let _ = std::fs::remove_file(cache_file);
        match error {
            ManagerError::ChecksumMismatch(_) => {
                ManagerError::ChecksumMismatch("安装包校验失败：文件可能损坏，请重试。".to_string())
            }
            other => other,
        }
    })?;
    ensure_not_canceled(&context.cancel)?;
    Ok(())
}

/// 解压到 staging 并映射 0.50..0.90 进度。
async fn extract_package(
    context: &PrepareContext<'_>,
    asset: &crate::ddnet_source::DdnetDownloadAsset,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    emit_stage(
        context.backend,
        PrepareStage::Extract,
        0.50,
        "正在解压安装包…",
    );
    ensure_not_canceled(&context.cancel)?;
    let cache = cache_file.to_path_buf();
    let staging = context.staging_dir.clone();
    let kind = crate::download::package_kind_for_asset_url(&asset.asset_url);
    tokio::task::spawn_blocking(move || {
        crate::download::extract_package_to_staging(&cache, &staging, kind)
    })
    .await
    .map_err(|error| ManagerError::Internal(format!("解压任务异常：{error}")))??;
    ensure_not_canceled(&context.cancel)?;
    emit_stage(
        context.backend,
        PrepareStage::Extract,
        0.90,
        "正在安装到目标目录…",
    );
    Ok(())
}

/// 把 staging 安装到目标目录并写入注册表。
async fn finalize_package(
    context: &PrepareContext<'_>,
    version: &str,
) -> Result<ClientInstallation, ManagerError> {
    emit_stage(
        context.backend,
        PrepareStage::Finalize,
        0.90,
        "正在完成客户端配置…",
    );
    // 安装一旦开始落盘就不允许取消，避免留下未登记的半成品目录。
    ensure_not_canceled(&context.cancel)?;
    // 下载/解压期间用户可能向目标目录写入内容，落盘前再确认一次。
    ensure_target_dir_available(context.target_dir)?;
    let staging = context.staging_dir.clone();
    let target = context.target_dir.to_path_buf();
    let target_existed = target.exists();
    let rollback_id = format!(
        "prepare-{}-{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    );
    let rollback = crate::download::install::rollback_dir_for(&target, &rollback_id);
    let target_for_install = target.clone();
    let install_result = tokio::task::spawn_blocking(move || -> Result<(), ManagerError> {
        let staged = crate::download::find_staged_client_dir(&staging)?;
        crate::download::install::install_staged_client(&staged, &target_for_install, &rollback)
    })
    .await
    .map_err(|error| ManagerError::Internal(format!("安装任务异常：{error}")))?;
    // install_staged_client 自身已处理回滚/恢复；这里不清空 target，避免误删恢复内容。
    install_result?;

    let target_text = context.target_dir.to_string_lossy().replace('\\', "/");
    let registered = register_prepared_client(context, &target_text, version);
    if let Err(error) = registered {
        // 仅当目标目录不是本次准备之前就存在时才清理，避免误删用户目录。
        if !target_existed {
            let _ = std::fs::remove_dir_all(&target);
        }
        return Err(error);
    }
    registered
}

/// 校验安装结果并写入注册表；新下载客户端强制带上版本与来源标记。
fn register_prepared_client(
    context: &PrepareContext<'_>,
    target_text: &str,
    version: &str,
) -> Result<ClientInstallation, ManagerError> {
    let mut client = crate::client_scan::validate_client_dir(context.target_dir)?;
    if client.health != crate::models::ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "已解压的客户端结构不完整：{:?}",
            client.health
        )));
    }
    client.version = Some(version.to_string());
    client.install_source = crate::models::ClientInstallSource::OfficialDownload;
    client.manager_owned = true;
    client.is_default = context.backend.registry.get_default_client()?.is_none();
    client.install_dir = target_text.to_string();
    context
        .backend
        .registry
        .upsert_client_installation(&client)?;
    Ok(client)
}

/// 确保缓存父目录存在。
fn ensure_stage_dir(context: &PrepareContext<'_>, cache_file: &Path) -> Result<(), ManagerError> {
    if let Some(parent) = cache_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| ManagerError::Internal(format!("无法创建下载目录：{error}")))?;
    }
    std::fs::create_dir_all(&context.staging_dir)
        .map_err(|error| ManagerError::Internal(format!("无法创建 staging 目录：{error}")))
}

/// 检查取消信号。
fn ensure_not_canceled(cancel: &CancellationToken) -> Result<(), ManagerError> {
    if cancel.is_cancelled() {
        Err(ManagerError::Internal("preparation canceled".to_string()))
    } else {
        Ok(())
    }
}

/// 当前平台标识（与 ddnet_source 的资产匹配规则一致）。
fn platform_id() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows-x86_64"
    }
    #[cfg(target_os = "linux")]
    {
        "linux-x86_64"
    }
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "unknown"
    }
}

/// 发送一条阶段进度事件。
fn emit_stage(backend: &Backend, stage: PrepareStage, progress: f32, detail: &str) {
    emit_prepare(
        &backend.events,
        PrepareProgress {
            stage,
            progress,
            detail: detail.to_string(),
            done: false,
            canceled: false,
            error: None,
            client: None,
        },
    );
}

/// 广播准备进度事件。
fn emit_prepare(events: &EventBus, event: PrepareProgress) {
    events.emit(AppEvent::PrepareProgress(Box::new(event)));
}

/// 把底层错误转成面向用户的一句提示。
fn friendly_error(error: &ManagerError) -> String {
    let text = error.to_string();
    if text.contains("cancel") {
        "已取消准备。".to_string()
    } else if text.contains("checksum") {
        "安装包校验失败：文件可能损坏，请重试。".to_string()
    } else if text.contains("network") || text.contains("request") || text.contains("dns") {
        "网络不可用或下载源超时，请检查网络后在「设置 → 客户端」里重试。".to_string()
    } else {
        format!("没有准备好 DDNet：{text}。可以稍后重试，或在设置里手动指定目录。")
    }
}
