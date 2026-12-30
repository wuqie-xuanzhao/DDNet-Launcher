//! 安装事务服务：校验缓存、解压 staging、替换安装目录、写历史与回滚。

use super::download::{
    complete_download_job_snapshot, enter_installing_snapshot, load_download_job_snapshot,
};
use super::events::{AppEvent, EventBus};
use super::Backend;
use crate::download::DownloadManager;
use crate::error::ManagerError;
use crate::models::{
    ClientHealth, ClientInstallation, DownloadJob, DownloadJobStatus, InstallHistoryRecord,
    InstallHistoryStatus,
};
use crate::registry::fingerprints::FingerprintRecord;
use crate::registry::ClientRegistry;
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 安装事务运行时上下文。
struct InstallContext {
    manager: DownloadManager,
    registry: ClientRegistry,
    cache_dir: PathBuf,
    events: EventBus,
    job_id: String,
    attempt_id: String,
    job: DownloadJob,
}

/// 安装历史写入参数。
struct InstallHistoryInput<'a> {
    attempt_id: &'a str,
    job: &'a DownloadJob,
    client: &'a ClientInstallation,
    rollback_dir: Option<&'a Path>,
    status: InstallHistoryStatus,
    error: Option<String>,
}

/// 回滚上下文。
struct RollbackContext {
    client: ClientInstallation,
    rollback_dir: PathBuf,
}

impl Backend {
    /// 校验并安装已下载的更新包。
    pub async fn install_downloaded_update(
        &self,
        job_id: &str,
    ) -> Result<DownloadJob, ManagerError> {
        self.ensure_storage_idle()?;
        self.ensure_launcher_update_idle()?;
        let Some(job) = load_download_job_snapshot(&self.manager, &self.registry, job_id)? else {
            return Err(ManagerError::NotFound(format!(
                "download job not found: {job_id}"
            )));
        };
        if !matches!(
            job.status,
            DownloadJobStatus::Verified | DownloadJobStatus::Failed
        ) {
            return Err(ManagerError::Internal(format!(
                "download job must be verified before install: {:?}",
                job.status
            )));
        }
        let recovery = crate::download::build_download_job_recovery(&job)?;
        if !recovery.can_install {
            return Err(ManagerError::Internal(format!(
                "download job cache is not installable: {:?}",
                recovery.cache_state
            )));
        }
        let attempt_id = format!(
            "install-{}-{}",
            job_id,
            OffsetDateTime::now_utc().unix_timestamp_nanos()
        );
        let context = InstallContext {
            manager: self.manager.clone(),
            registry: self.registry.clone(),
            cache_dir: self.cache_dir.clone(),
            events: self.events.clone(),
            job_id: job_id.to_string(),
            attempt_id,
            job,
        };
        // 先原子抢占 Installing 状态，避免双击并发操作同一 staging/rollback 目录。
        enter_installing_state(&context)?;
        let mut client = match load_install_target(&self.registry, &context.job) {
            Ok(client) => client,
            Err(error) => {
                return finish_install_failure(&context, error, None);
            }
        };
        let job_id_owned = job_id.to_string();
        let result =
            tokio::task::spawn_blocking(move || run_install_blocking(context, &mut client)).await;
        match result {
            Ok(install_result) => install_result,
            Err(error) => {
                let panic_error =
                    ManagerError::Internal(format!("install blocking task panicked: {error}"));
                let failed = self.manager.update(&job_id_owned, |job| {
                    job.status = DownloadJobStatus::Failed;
                    job.error = Some(panic_error.to_string());
                });
                if let Ok(job) = failed {
                    let _ = self.registry.upsert_download_job(&job);
                    self.events.emit(AppEvent::InstallFailed(job));
                }
                Err(panic_error)
            }
        }
    }

    /// 回滚一次已完成的安装事务。
    pub async fn rollback_client_installation(
        &self,
        history_id: &str,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let rollback_ctx = resolve_rollback_context(&self.registry, history_id)?;
        if crate::process::is_client_running(Path::new(&rollback_ctx.client.executable_path))? {
            return Err(ManagerError::ClientRunning(
                "target client is running; close it before rollback".to_string(),
            ));
        }
        let rollback_dir = rollback_ctx.rollback_dir.clone();
        let install_dir = PathBuf::from(&rollback_ctx.client.install_dir);
        tokio::task::spawn_blocking(move || {
            crate::download::install::restore_rollback(&install_dir, &rollback_dir)
        })
        .await
        .map_err(|error| ManagerError::Internal(format!("rollback task panicked: {error}")))??;
        apply_rollback_validation(&rollback_ctx.client, &self.registry, history_id)
    }
}

/// 切换任务到 Installing 状态并通知 UI。
fn enter_installing_state(context: &InstallContext) -> Result<(), ManagerError> {
    enter_installing_snapshot(&context.manager, &context.registry, &context.job_id)?;
    context
        .events
        .emit(AppEvent::InstallProgress(context.job_id.clone()));
    Ok(())
}

/// 在 blocking 线程内执行安装主体。
fn run_install_blocking(
    context: InstallContext,
    client: &mut ClientInstallation,
) -> Result<DownloadJob, ManagerError> {
    let cache_path = PathBuf::from(&context.job.cache_path);
    // 每次尝试使用独立 install id，避免重试时覆盖上一次失败安装留下的回滚备份与历史记录。
    let staging_dir = context.cache_dir.join("staging").join(&context.attempt_id);
    let rollback_dir = crate::download::install::rollback_dir_for(
        Path::new(&client.install_dir),
        &context.attempt_id,
    );
    let package_kind = crate::download::package_kind_for_asset_url(&context.job.asset_url);
    if package_kind == crate::download::PackageKind::SetupExe {
        return run_setup_install_transaction(&context, client, &cache_path, &rollback_dir);
    }
    let install_result: Result<(), ManagerError> =
        crate::download::auto_install_guard(package_kind)
            .and_then(|()| {
                let setup_instance = Path::new(&client.install_dir)
                    .join("QmClient-Setup.ini")
                    .is_file();
                if setup_instance
                    && crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient"
                    && matches!(
                        package_kind,
                        crate::download::PackageKind::SevenZip | crate::download::PackageKind::Zip
                    )
                {
                    return Err(ManagerError::Internal(
                        "QmClient Setup 安装实例禁止用 7z/zip 覆盖，请使用 Setup 静默安装。"
                            .to_string(),
                    ));
                }
                Ok(())
            })
            .and_then(|()| {
                crate::download::verify_downloaded_file(
                    &cache_path,
                    &context.job.sha256,
                    context.job.size,
                )
            })
            .and_then(|()| {
                crate::download::extract_package_to_staging(&cache_path, &staging_dir, package_kind)
            })
            .and_then(|()| crate::download::find_staged_client_dir(&staging_dir))
            .and_then(|staged_client_dir| {
                if crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient"
                    && crate::process::is_qmclient_install_blocked()
                {
                    return Err(ManagerError::ClientRunning(
                        "QmClient、DDNet 或 QmClient 更新器正在运行，请先关闭后重试。".to_string(),
                    ));
                }
                if crate::process::is_client_running(Path::new(&client.executable_path))? {
                    return Err(ManagerError::ClientRunning(
                        "target client is running; close it before install".to_string(),
                    ));
                }
                crate::download::install::install_staged_client(
                    &staged_client_dir,
                    Path::new(&client.install_dir),
                    &rollback_dir,
                )
            });
    match install_result {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&staging_dir);
            finish_install_success(context, client, &rollback_dir)
        }
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging_dir);
            finish_install_failure(&context, error, Some(&rollback_dir))
        }
    }
}

/// 校验并执行 Setup 静默安装事务；安装前复制一份可回滚的旧目录。
fn run_setup_install_transaction(
    context: &InstallContext,
    client: &mut ClientInstallation,
    cache_path: &Path,
    rollback_dir: &Path,
) -> Result<DownloadJob, ManagerError> {
    if let Err(error) =
        crate::download::verify_downloaded_file(cache_path, &context.job.sha256, context.job.size)
    {
        return finish_install_failure(context, error, None);
    }
    let install_dir = PathBuf::from(&client.install_dir);
    if let Err(error) = backup_setup_install_dir(&install_dir, rollback_dir) {
        return finish_install_failure(context, error, None);
    }
    let result = run_qmclient_setup_install(context, client, cache_path);
    match result {
        Ok(()) => match finish_setup_install_success(context, client, Some(rollback_dir)) {
            Ok(job) => Ok(job),
            Err(error) => restore_setup_failure(context, error, &install_dir, rollback_dir),
        },
        Err(error) => restore_setup_failure(context, error, &install_dir, rollback_dir),
    }
}

/// Setup 失败或后置校验失败时恢复旧安装目录。
fn restore_setup_failure(
    context: &InstallContext,
    error: ManagerError,
    install_dir: &Path,
    rollback_dir: &Path,
) -> Result<DownloadJob, ManagerError> {
    let message = if rollback_dir.exists() {
        match crate::download::install::restore_rollback(install_dir, rollback_dir) {
            Ok(()) => error.to_string(),
            Err(rollback) => format!(
                "{error}; rollback restore failed: {rollback} (backup: {})",
                rollback_dir.display()
            ),
        }
    } else {
        error.to_string()
    };
    finish_install_failure(
        context,
        ManagerError::Internal(message),
        rollback_dir.exists().then_some(rollback_dir),
    )
}

/// 把 Setup 形态安装目录复制到回滚目录，保留旧版本供失败恢复或用户回滚。
fn backup_setup_install_dir(install_dir: &Path, rollback_dir: &Path) -> Result<(), ManagerError> {
    if rollback_dir.exists() {
        return Err(ManagerError::Internal(format!(
            "rollback directory already exists: {}",
            rollback_dir.display()
        )));
    }
    if !install_dir.exists() {
        return Ok(());
    }
    if let Some(parent) = rollback_dir.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create rollback parent: {error}"))
        })?;
    }
    for entry in walkdir::WalkDir::new(install_dir) {
        let entry = entry.map_err(|error| {
            ManagerError::Internal(format!("failed to read install dir for backup: {error}"))
        })?;
        let relative = entry.path().strip_prefix(install_dir).map_err(|error| {
            ManagerError::Internal(format!("failed to resolve backup relative path: {error}"))
        })?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let destination = rollback_dir.join(relative);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&destination).map_err(|error| {
                ManagerError::Internal(format!("failed to create rollback directory: {error}"))
            })?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    ManagerError::Internal(format!("failed to create rollback directory: {error}"))
                })?;
            }
            std::fs::copy(entry.path(), &destination).map_err(|error| {
                ManagerError::Internal(format!("failed to copy file into rollback dir: {error}"))
            })?;
        } else {
            return Err(ManagerError::Internal(format!(
                "unsupported special file in install dir during backup: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

/// 使用 QmClient Setup 静默安装器更新 Setup 形态实例。
fn run_qmclient_setup_install(
    context: &InstallContext,
    client: &ClientInstallation,
    setup_path: &Path,
) -> Result<(), ManagerError> {
    if crate::client_catalog::normalize_client_id(&client.client_id) != "qmclient" {
        return Err(ManagerError::Internal(
            "QmClient Setup installer can only update QmClient installations".to_string(),
        ));
    }
    let install_dir = Path::new(&client.install_dir);
    if !install_dir.join("QmClient-Setup.ini").is_file() {
        return Err(ManagerError::Internal(
            "QmClient Setup 包只能用于 Setup 形态实例；受管 7z 实例请使用 QmClient-windows.7z。"
                .to_string(),
        ));
    }
    if crate::process::is_qmclient_install_blocked() {
        return Err(ManagerError::ClientRunning(
            "QmClient、DDNet 或 QmClient 更新器正在运行，请先关闭后重试。".to_string(),
        ));
    }
    if !setup_path.is_file() {
        return Err(ManagerError::NotFound(format!(
            "QmClient Setup installer not found: {}",
            setup_path.display()
        )));
    }
    let storage_path = install_dir.join("storage.cfg");
    let storage_backup = match std::fs::read(&storage_path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(ManagerError::Internal(format!(
                "读取现有 storage.cfg 失败，拒绝继续安装：{error}"
            )));
        }
    };
    let mut command = std::process::Command::new(setup_path);
    command
        .current_dir(install_dir)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOICONS"])
        .arg(format!("/DIR={}", install_dir.display()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output_result = command.output();
    if let Some(bytes) = storage_backup.as_ref() {
        std::fs::write(&storage_path, bytes).map_err(|error| {
            ManagerError::Internal(format!("恢复安装目录 storage.cfg 失败：{error}"))
        })?;
    }
    let output = output_result.map_err(|error| {
        ManagerError::Internal(format!(
            "启动 QmClient Setup 安装器失败（job {}）: {error}",
            context.job.id
        ))
    })?;
    let code = output.status.code().unwrap_or(-1);
    if !output.status.success() && code != 3010 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(ManagerError::Internal(format!(
            "QmClient Setup 静默安装失败（退出码 {code}）{}",
            if detail.is_empty() {
                String::new()
            } else {
                format!("：{detail}")
            }
        )));
    }
    Ok(())
}

/// Setup 静默安装成功后重新校验目录并写入记录。
fn finish_setup_install_success(
    context: &InstallContext,
    client: &mut ClientInstallation,
    rollback_dir: Option<&Path>,
) -> Result<DownloadJob, ManagerError> {
    let verified = crate::client_scan::validate_client_dir(Path::new(&client.install_dir))
        .map_err(|error| {
            ManagerError::Internal(format!("Setup 安装完成后校验客户端目录失败：{error}"))
        })?;
    if verified.health != ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "Setup 安装完成后客户端结构不完整：{:?}",
            verified.health
        )));
    }
    // 以安装器落盘后可读到的实际版本为准；读取不到时才回退到任务目标版本。
    client.version = verified
        .version
        .clone()
        .or_else(|| Some(context.job.version.clone()));
    client.health = verified.health;
    client.executable_path = verified.executable_path;
    client.storage_cfg_path = verified.storage_cfg_path;
    client.data_dir = verified.data_dir;
    client.last_scanned_at = verified.last_scanned_at;
    context.registry.upsert_client_installation(client)?;
    let _ = record_fingerprint_after_install(context, client);
    let job = complete_download_job_snapshot(&context.manager, &context.registry, &context.job_id)?;
    let _ = context
        .registry
        .record_install_history(&install_history_record(InstallHistoryInput {
            attempt_id: &context.attempt_id,
            job: &context.job,
            client,
            rollback_dir: rollback_dir.filter(|path| path.exists()),
            status: InstallHistoryStatus::Completed,
            error: None,
        }));
    context.events.emit(AppEvent::InstallCompleted(job.clone()));
    Ok(job)
}

/// 安装前读取并复检目标客户端。
fn load_install_target(
    registry: &ClientRegistry,
    job: &DownloadJob,
) -> Result<ClientInstallation, ManagerError> {
    let mut client = registry
        .list_client_installations()?
        .into_iter()
        .find(|client| client.id == job.client_installation_id)
        .ok_or_else(|| {
            ManagerError::NotFound(format!(
                "client installation not found: {}",
                job.client_installation_id
            ))
        })?;
    let target = crate::client_scan::validate_client_dir(Path::new(&client.install_dir))?;
    if target.health != ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "target client is not healthy before install: {:?}",
            target.health
        )));
    }
    if crate::process::is_client_running(Path::new(&target.executable_path))? {
        return Err(ManagerError::ClientRunning(
            "target client is running; close it before install".to_string(),
        ));
    }
    client.install_dir = target.install_dir;
    client.executable_path = target.executable_path;
    Ok(client)
}

/// 文件替换成功后写注册表与历史。
fn finish_install_success(
    context: InstallContext,
    client: &mut ClientInstallation,
    rollback_dir: &Path,
) -> Result<DownloadJob, ManagerError> {
    let previous_version = client.version.clone();
    let previous_executable_path = client.executable_path.clone();
    client.version = Some(context.job.version.clone());
    client.health = ClientHealth::Ok;
    if let Err(error) = context.registry.upsert_client_installation(client) {
        let restore_message = match crate::download::install::restore_rollback(
            Path::new(&client.install_dir),
            rollback_dir,
        ) {
            Ok(()) => {
                client.version = previous_version;
                client.executable_path = previous_executable_path;
                "rollback restored".to_string()
            }
            Err(restore_error) => format!("rollback restore failed: {restore_error}"),
        };
        let preserved_rollback = rollback_dir.exists().then_some(rollback_dir);
        return finish_install_failure(
            &context,
            ManagerError::Internal(format!(
                "registry update failed after file replacement: {error}; {restore_message}; rollback_dir={}",
                rollback_dir.display()
            )),
            preserved_rollback,
        );
    }
    let _ = record_fingerprint_after_install(&context, client);
    let job = complete_download_job_snapshot(&context.manager, &context.registry, &context.job_id)?;
    let _ = context
        .registry
        .record_install_history(&install_history_record(InstallHistoryInput {
            attempt_id: &context.attempt_id,
            job: &context.job,
            client,
            rollback_dir: rollback_dir.exists().then_some(rollback_dir),
            status: InstallHistoryStatus::Completed,
            error: None,
        }));
    context.events.emit(AppEvent::InstallCompleted(job.clone()));
    Ok(job)
}

/// 从新安装的 exe 记录指纹（失败不阻断安装）。
fn record_fingerprint_after_install(
    context: &InstallContext,
    client: &ClientInstallation,
) -> Result<(), ManagerError> {
    let exe_path = Path::new(&client.executable_path);
    let (company, product) = match crate::pe::read_version_info(exe_path) {
        Ok(info) => (info.company_name, info.product_name),
        Err(_) => (None, None),
    };
    let exe_sha256 =
        crate::download::verify::compute_file_sha256_hex(exe_path).map_err(|error| {
            ManagerError::Internal(format!("failed to hash installed executable: {error}"))
        })?;
    context
        .registry
        .record_client_fingerprint(FingerprintRecord {
            sha256: &exe_sha256,
            client_id: &client.client_id,
            display_name: &client.display_name,
            version: Some(context.job.version.as_str()),
            company_name: company.as_deref(),
            product_name: product.as_deref(),
        })
}

/// 安装失败：写历史、更新任务状态并广播事件。
fn finish_install_failure(
    context: &InstallContext,
    error: ManagerError,
    rollback_dir: Option<&Path>,
) -> Result<DownloadJob, ManagerError> {
    if let Ok(Some(client)) = context
        .registry
        .client_installation_by_id(&context.job.client_installation_id)
    {
        let _ = context
            .registry
            .record_install_history(&install_history_record(InstallHistoryInput {
                attempt_id: &context.attempt_id,
                job: &context.job,
                client: &client,
                rollback_dir,
                status: InstallHistoryStatus::Failed,
                error: Some(error.to_string()),
            }));
    }
    let message = error.to_string();
    let job = context.manager.update(&context.job_id, |job| {
        job.status = DownloadJobStatus::Failed;
        job.error = Some(message);
    })?;
    context.registry.upsert_download_job(&job)?;
    context.events.emit(AppEvent::InstallFailed(job.clone()));
    Ok(job)
}

/// 构造一条安装历史记录。
fn install_history_record(input: InstallHistoryInput<'_>) -> InstallHistoryRecord {
    let completed_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .ok()
        .or_else(|| Some("1970-01-01T00:00:00Z".to_string()));
    let rollback_path = input
        .rollback_dir
        .filter(|path| path.exists())
        .map(|path| path.to_string_lossy().replace('\\', "/"));
    InstallHistoryRecord {
        id: input.attempt_id.to_string(),
        job_id: input.job.id.clone(),
        client_installation_id: input.client.id.clone(),
        client_id: input.job.client_id.clone(),
        version: input.job.version.clone(),
        asset_url: input.job.asset_url.clone(),
        package_kind: crate::download::package_kind_for_asset_url(&input.job.asset_url)
            .as_str()
            .to_string(),
        status: input.status,
        rollback_path,
        error: input.error,
        completed_at,
    }
}

/// 反查回滚所需的历史、客户端与回滚目录。
fn resolve_rollback_context(
    registry: &ClientRegistry,
    history_id: &str,
) -> Result<RollbackContext, ManagerError> {
    let record = registry.install_history_by_id(history_id)?.ok_or_else(|| {
        ManagerError::NotFound(format!("install history not found: {history_id}"))
    })?;
    if record.status != InstallHistoryStatus::Completed {
        return Err(ManagerError::Internal(format!(
            "install history {history_id} is not Completed (current: {:?}); only successful installs can be rolled back",
            record.status
        )));
    }
    let rollback_path = record.rollback_path.ok_or_else(|| {
        ManagerError::Internal(format!(
            "install history {history_id} has no rollback_path; cannot restore"
        ))
    })?;
    let rollback_dir = PathBuf::from(&rollback_path);
    if !rollback_dir.exists() {
        return Err(ManagerError::NotFound(format!(
            "rollback dir no longer exists on disk: {rollback_path} (it may have been cleaned up by a launcher restart)"
        )));
    }
    let client = registry
        .client_installation_by_id(&record.client_installation_id)?
        .ok_or_else(|| {
            ManagerError::NotFound(format!(
                "client installation not found: {}",
                record.client_installation_id
            ))
        })?;
    Ok(RollbackContext {
        client,
        rollback_dir,
    })
}

/// 回滚后重新校验目录并更新注册表与历史状态。
fn apply_rollback_validation(
    client: &ClientInstallation,
    registry: &ClientRegistry,
    history_id: &str,
) -> Result<ClientInstallation, ManagerError> {
    let install_dir = PathBuf::from(&client.install_dir);
    let verified = crate::client_scan::validate_client_dir(&install_dir).map_err(|error| {
        ManagerError::Internal(format!(
            "rollback succeeded but validation failed: {error}; install_dir={}",
            install_dir.display()
        ))
    })?;
    if verified.health != ClientHealth::Ok {
        return Err(ManagerError::Internal(format!(
            "rolled-back client is not healthy: {:?}",
            verified.health
        )));
    }
    let mut updated = client.clone();
    updated.install_dir = verified.install_dir;
    updated.executable_path = verified.executable_path;
    updated.storage_cfg_path = verified.storage_cfg_path;
    updated.data_dir = verified.data_dir;
    updated.version = verified.version;
    updated.health = verified.health;
    updated.last_scanned_at = verified.last_scanned_at;
    registry.upsert_client_installation(&updated)?;
    if let Err(error) =
        registry.update_install_history_status(history_id, &InstallHistoryStatus::RolledBack)
    {
        log::error!("failed to mark install history {history_id} as RolledBack: {error}");
    }
    Ok(updated)
}

#[cfg(test)]
#[path = "../test/service_install.rs"]
mod tests;
