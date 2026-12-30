//! 首次运行准备客户端：查询 DDNet 官方最新版、下载、校验、解压并登记。

use super::events::{AppEvent, EventBus, OfficialInstallProgress, PrepareProgress, PrepareStage};
use super::Backend;
use crate::download::verify::VerifyProgressSink;
use crate::error::ManagerError;
use crate::models::{ClientInstallation, InstallHistoryRecord, InstallHistoryStatus};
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

/// 安装进度事件分流目标。
#[derive(Clone, Debug)]
pub(super) enum InstallProgressMode {
    /// 首次引导准备客户端。
    Prepare,
    /// 主界面安装官方历史版本。
    Official {
        /// 客户端标识。
        client_id: String,
        /// 目标版本号。
        version: String,
    },
}

impl InstallProgressMode {
    /// 进度提示中使用的客户端名称。
    fn display_name(&self) -> &str {
        match self {
            Self::Prepare => "DDNet",
            Self::Official { client_id, .. } => match client_id.as_str() {
                "ddnet" => "DDNet",
                "teeworlds" => "Teeworlds",
                _ => client_id,
            },
        }
    }
}

/// 校验阶段进度转发器。
struct PrepareVerifySink {
    events: EventBus,
    mode: InstallProgressMode,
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
            &self.mode,
            PrepareProgress {
                stage: PrepareStage::Verify,
                progress: 0.45 + ratio * 0.05,
                detail: format!(
                    "正在校验 {} {} 安装包…",
                    self.mode.display_name(),
                    self.version
                ),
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
    progress_mode: InstallProgressMode,
}

/// 已完成版本与校验信息解析的官方安装包。
pub(super) struct InstallPackage {
    /// 客户端标识。
    pub(super) client_id: String,
    /// 客户端展示名。
    pub(super) display_name: String,
    /// 版本号。
    pub(super) version: String,
    /// 安装包下载地址。
    pub(super) asset_url: String,
    /// 期望 SHA-256。
    pub(super) sha256: String,
    /// 安装包字节大小。
    pub(super) size: u64,
}

/// 安装包下载使用的镜像候选与网络路由。
struct PackageDownloadNetwork<'a> {
    candidate_urls: &'a [String],
    extra_hosts: &'a [String],
    route: Option<&'a crate::models::NetworkRouteConfig>,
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
        self.ensure_storage_idle()?;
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
            progress_mode: InstallProgressMode::Prepare,
        };
        let result = prepare_and_install(&context).await;
        self.prepare_cancel.clear();
        finish_prepare_job(self, &context, result)
    }
}

/// 下载并安装已解析的官方安装包到指定目录。
pub(super) async fn install_resolved_package(
    backend: &Backend,
    target_dir: &Path,
    package: InstallPackage,
    progress_mode: InstallProgressMode,
) -> Result<ClientInstallation, ManagerError> {
    let cancel = CancellationToken::new();
    backend.prepare_cancel.set(cancel.clone());
    let timestamp = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    let cache_file = backend
        .cache_dir
        .join("prepare")
        .join(format!("{}-{timestamp}.bin", package.client_id));
    let staging_dir = backend
        .cache_dir
        .join("staging")
        .join(format!("prepare-{}-{timestamp}", package.client_id));
    let context = PrepareContext {
        backend,
        target_dir,
        cancel: cancel.clone(),
        cache_file,
        staging_dir,
        progress_mode,
    };
    let result = async {
        ensure_target_dir_available(target_dir)?;
        emit_stage(
            &context,
            PrepareStage::QueryRelease,
            0.05,
            &format!(
                "已选定 {} {}，准备下载…",
                package.display_name, package.version
            ),
        );
        install_package(&context, &package).await
    }
    .await;
    backend.prepare_cancel.clear();
    finish_prepare_job(backend, &context, result)
}

/// 清理临时文件并广播最终状态。
fn finish_prepare_job(
    backend: &Backend,
    context: &PrepareContext<'_>,
    result: Result<ClientInstallation, ManagerError>,
) -> Result<ClientInstallation, ManagerError> {
    match result {
        Ok(client) => {
            let _ = std::fs::remove_dir_all(&context.staging_dir);
            let _ = std::fs::remove_file(&context.cache_file);
            emit_prepare(
                &backend.events,
                &context.progress_mode,
                PrepareProgress {
                    stage: PrepareStage::Finished,
                    progress: 1.0,
                    detail: "下载校验完成，客户端已登记。".to_string(),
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
            let canceled = context.cancel.is_cancelled();
            let detail = if canceled {
                "已取消准备。".to_string()
            } else {
                "没有准备好客户端，可以稍后重试。".to_string()
            };
            emit_prepare(
                &backend.events,
                &context.progress_mode,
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

/// 执行准备流程主体。
async fn prepare_and_install(
    context: &PrepareContext<'_>,
) -> Result<ClientInstallation, ManagerError> {
    let backend = context.backend;
    ensure_target_dir_available(context.target_dir)?;
    emit_stage(
        context,
        PrepareStage::QueryRelease,
        0.0,
        "正在查询 DDNet 最新版本…",
    );
    let settings = backend.load_settings().unwrap_or_default();
    let route = settings.network_route.clone();
    let asset = crate::ddnet_source::check_official_download(
        crate::official_releases::current_platform_id(),
        route.as_ref(),
    )
    .await?
    .ok_or_else(|| ManagerError::Internal("没有找到适用于当前平台的 DDNet 官方下载".to_string()))?;
    emit_stage(
        context,
        PrepareStage::QueryRelease,
        0.05,
        &format!("已找到 DDNet {}，准备下载…", asset.version),
    );
    ensure_not_canceled(&context.cancel)?;
    let package = InstallPackage {
        client_id: "ddnet".to_string(),
        display_name: "DDNet".to_string(),
        version: asset.version,
        asset_url: asset.asset_url,
        sha256: asset.sha256,
        size: asset.size,
    };
    install_package(context, &package).await
}

/// 按下载、校验、解压、落盘顺序安装一个已解析官方安装包。
async fn install_package(
    context: &PrepareContext<'_>,
    package: &InstallPackage,
) -> Result<ClientInstallation, ManagerError> {
    let settings = context.backend.load_settings().unwrap_or_default();
    let route = settings.network_route.clone();
    let mirror_prefixes = crate::mirror::resolve_prefixes(&settings.mirror_prefixes);
    let candidate_urls = crate::mirror::build_candidate_urls(&package.asset_url, &mirror_prefixes);
    let mut extra_hosts = settings.extra_trusted_hosts.clone();
    for host in crate::mirror::extract_mirror_hosts(&mirror_prefixes) {
        if !extra_hosts
            .iter()
            .any(|item| item.eq_ignore_ascii_case(&host))
        {
            extra_hosts.push(host);
        }
    }
    let network = PackageDownloadNetwork {
        candidate_urls: &candidate_urls,
        extra_hosts: &extra_hosts,
        route: route.as_ref(),
    };
    download_package(context, package, &network).await?;
    verify_package(context, package).await?;
    extract_package(context, package).await?;
    finalize_package(context, package).await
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
    package: &InstallPackage,
    network: &PackageDownloadNetwork<'_>,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    ensure_stage_dir(context, cache_file)?;
    let events = context.backend.events.clone();
    let progress_mode = context.progress_mode.clone();
    let version = package.version.clone();
    let display_name = package.display_name.clone();
    let expected_size = package.size;
    let mut last_emit = Instant::now();
    let mut last_bytes: u64 = 0;
    let cancel = context.cancel.clone();
    let result = crate::download::download_asset_to_file(
        crate::download::DownloadFileRequest {
            asset_url: &package.asset_url,
            cache_path: cache_file,
            expected_size,
            route: network.route,
            candidate_urls: network.candidate_urls,
            extra_hosts: network.extra_hosts,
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
                    &progress_mode,
                    PrepareProgress {
                        stage: PrepareStage::Download,
                        progress: 0.05 + ratio * 0.40,
                        detail: format!("正在下载 {display_name} {version}…"),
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
    package: &InstallPackage,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    emit_stage(context, PrepareStage::Verify, 0.45, "正在校验安装包…");
    ensure_not_canceled(&context.cancel)?;
    let sink = PrepareVerifySink {
        events: context.backend.events.clone(),
        mode: context.progress_mode.clone(),
        version: package.version.clone(),
        last_emit: Mutex::new(None),
    };
    crate::download::verify::verify_downloaded_file_with_progress(
        cache_file,
        &package.sha256,
        package.size,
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
    package: &InstallPackage,
) -> Result<(), ManagerError> {
    let cache_file = &context.cache_file;
    emit_stage(context, PrepareStage::Extract, 0.50, "正在解压安装包…");
    ensure_not_canceled(&context.cancel)?;
    let cache = cache_file.to_path_buf();
    let staging = context.staging_dir.clone();
    let kind = crate::download::package_kind_for_asset_url(&package.asset_url);
    tokio::task::spawn_blocking(move || {
        crate::download::extract_package_to_staging(&cache, &staging, kind)
    })
    .await
    .map_err(|error| ManagerError::Internal(format!("解压任务异常：{error}")))??;
    ensure_not_canceled(&context.cancel)?;
    emit_stage(context, PrepareStage::Extract, 0.90, "正在安装到目标目录…");
    Ok(())
}

/// 把 staging 安装到目标目录并写入注册表。
async fn finalize_package(
    context: &PrepareContext<'_>,
    package: &InstallPackage,
) -> Result<ClientInstallation, ManagerError> {
    emit_stage(context, PrepareStage::Finalize, 0.90, "正在完成客户端配置…");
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
    let registered = register_prepared_client(context, &target_text, package);
    if let Err(error) = registered {
        // 仅当目标目录不是本次准备之前就存在时才清理，避免误删用户目录。
        if !target_existed {
            let _ = std::fs::remove_dir_all(&target);
        }
        return Err(error);
    }
    if let Ok(client) = &registered {
        if matches!(context.progress_mode, InstallProgressMode::Official { .. }) {
            if let Err(error) = record_official_install_history(context.backend, package, client) {
                log::error!("failed to record official install history: {error}");
            }
        }
    }
    registered
}

/// 记录一次官方历史版本安装，供更新页的安装历史展示与版本回切使用。
fn record_official_install_history(
    backend: &Backend,
    package: &InstallPackage,
    client: &ClientInstallation,
) -> Result<(), ManagerError> {
    let now = time::OffsetDateTime::now_utc();
    let completed_at = now
        .format(&time::format_description::well_known::Rfc3339)
        .ok();
    backend
        .registry
        .record_install_history(&InstallHistoryRecord {
            id: format!(
                "official-{}-{}-{}",
                package.client_id,
                package.version,
                now.unix_timestamp_nanos()
            ),
            job_id: format!("official-{}", client.id),
            client_installation_id: client.id.clone(),
            client_id: package.client_id.clone(),
            version: package.version.clone(),
            asset_url: package.asset_url.clone(),
            package_kind: crate::download::package_kind_for_asset_url(&package.asset_url)
                .as_str()
                .to_string(),
            status: InstallHistoryStatus::Completed,
            rollback_path: None,
            error: None,
            completed_at,
        })
}

/// 校验安装结果并写入注册表；新下载客户端强制带上版本与来源标记。
fn register_prepared_client(
    context: &PrepareContext<'_>,
    target_text: &str,
    package: &InstallPackage,
) -> Result<ClientInstallation, ManagerError> {
    let mut client = crate::client_scan::validate_client_dir(context.target_dir)?;
    if client.health != crate::models::ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "已解压的客户端结构不完整：{:?}",
            client.health
        )));
    }
    client.client_id = package.client_id.clone();
    if let Some(entry) = crate::client_catalog::catalog_entry_by_id(&package.client_id) {
        client.display_name = entry.display_name.to_string();
        client.upstream_url = entry.upstream_url.map(str::to_string);
    }
    client.version = Some(package.version.clone());
    client.install_source = crate::models::ClientInstallSource::OfficialDownload;
    client.manager_owned = true;
    client.update_policy = crate::models::ClientUpdatePolicy::Notify;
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

/// 发送一条阶段进度事件。
fn emit_stage(context: &PrepareContext<'_>, stage: PrepareStage, progress: f32, detail: &str) {
    emit_prepare(
        &context.backend.events,
        &context.progress_mode,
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

/// 按安装来源广播准备进度或官方版本安装进度。
fn emit_prepare(events: &EventBus, mode: &InstallProgressMode, event: PrepareProgress) {
    match mode {
        InstallProgressMode::Prepare => {
            events.emit(AppEvent::PrepareProgress(Box::new(event)));
        }
        InstallProgressMode::Official { client_id, version } => {
            events.emit(AppEvent::OfficialInstallProgress(Box::new(
                OfficialInstallProgress {
                    client_id: client_id.clone(),
                    version: version.clone(),
                    progress: event,
                },
            )));
        }
    }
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
