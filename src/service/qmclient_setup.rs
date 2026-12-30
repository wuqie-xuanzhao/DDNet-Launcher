//! QmClient Windows Setup 首次安装流程。
//!
//! Setup 仅用于全新安装 QmClient 到独立目录；Setup 共用 AppId，多实例并存
//! 仍应使用 7z 包。下载、校验与静默安装均在启动器内完成，不调用客户端自更新器。

use super::Backend;
use crate::error::ManagerError;
use crate::models::{
    AppSettings, CheckClientUpdateRequest, ClientHealth, ClientInstallSource, ClientInstallation,
    ClientUpdateCheck, UpdateAction,
};

impl Backend {
    /// 下载并静默安装最新稳定版 QmClient Setup 到启动器默认目录。
    pub async fn install_latest_qmclient_setup(&self) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        self.ensure_launcher_update_idle()?;
        if !cfg!(windows) {
            return Err(ManagerError::Internal(
                "QmClient Setup 静默安装仅在 Windows 可用。".to_string(),
            ));
        }
        if crate::process::is_qmclient_install_blocked() {
            return Err(ManagerError::ClientRunning(
                "QmClient、DDNet 或 QmClient 更新器正在运行，请先关闭后重试。".to_string(),
            ));
        }
        self.official_install_busy
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .map_err(|_| ManagerError::Internal("已有客户端下载或安装任务进行中。".to_string()))?;
        let result = self.install_latest_qmclient_setup_inner().await;
        self.official_install_busy
            .store(false, std::sync::atomic::Ordering::SeqCst);
        result
    }

    async fn install_latest_qmclient_setup_inner(
        &self,
    ) -> Result<ClientInstallation, ManagerError> {
        let existing_qmclient =
            self.registry
                .list_client_installations()?
                .into_iter()
                .any(|client| {
                    crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient"
                });
        if existing_qmclient {
            return Err(ManagerError::Internal(
                "已登记 QmClient 实例；Setup 共用 AppId 不支持 multi-instance，请改用 7z 安装或更新现有实例。"
                    .to_string(),
            ));
        }
        let target = crate::paths::default_qmclient_client_dir();
        ensure_empty_target(&target)?;
        let target_existed = target.exists();
        let settings = self.load_settings().unwrap_or_default();
        let update = self.resolve_latest_setup_update(&settings).await?;
        let cache_path = self.download_and_verify_setup(&settings, &update).await?;
        let result = self.finish_setup_install(&cache_path, &target, &update);
        cleanup_setup_download(&cache_path);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&target);
            if target_existed {
                let _ = std::fs::create_dir_all(&target);
            }
        }
        result
    }

    fn finish_setup_install(
        &self,
        cache_path: &std::path::Path,
        target: &std::path::Path,
        update: &ClientUpdateCheck,
    ) -> Result<ClientInstallation, ManagerError> {
        ensure_empty_target(target)?;
        if crate::process::is_qmclient_install_blocked() {
            return Err(ManagerError::ClientRunning(
                "QmClient、DDNet 或 QmClient 更新器正在运行，请先关闭后重试。".to_string(),
            ));
        }
        run_setup_installer(cache_path, target)?;
        self.register_setup_client(update, target)
    }

    async fn resolve_latest_setup_update(
        &self,
        settings: &AppSettings,
    ) -> Result<ClientUpdateCheck, ManagerError> {
        let preferred = if cfg!(target_arch = "aarch64") {
            "QmClient-Setup-arm64.exe"
        } else {
            "QmClient-Setup.exe"
        };
        let request = CheckClientUpdateRequest {
            client_id: "qmclient".to_string(),
            client_installation_id: None,
            channel: "stable".to_string(),
            manifest_url: None,
            platform: None,
            network_route: settings.network_route.clone(),
            use_manifest_source: false,
        };
        let update = crate::update_source::check_client_update_with_preference(
            &request,
            None,
            Some(&self.cache_dir),
            Some(preferred),
        )
        .await?;
        if update.action != UpdateAction::Download {
            return Err(ManagerError::Internal(update.message.unwrap_or_else(
                || "QmClient 更新源未提供可下载的 Setup 安装包。".to_string(),
            )));
        }
        if crate::download::package_kind_for_asset_url(&update.asset.asset_url)
            != crate::download::PackageKind::SetupExe
        {
            return Err(ManagerError::Internal(
                "QmClient 首次安装需要 Setup 资产，当前资产不是 Windows Setup。".to_string(),
            ));
        }
        Ok(update)
    }

    async fn download_and_verify_setup(
        &self,
        settings: &AppSettings,
        update: &ClientUpdateCheck,
    ) -> Result<std::path::PathBuf, ManagerError> {
        let mirror_prefixes = crate::mirror::resolve_prefixes(&settings.mirror_prefixes);
        let candidate_urls =
            crate::mirror::build_candidate_urls(&update.asset.asset_url, &mirror_prefixes);
        let mut extra_hosts = settings.extra_trusted_hosts.clone();
        for host in crate::mirror::extract_mirror_hosts(&mirror_prefixes) {
            if !extra_hosts
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&host))
            {
                extra_hosts.push(host);
            }
        }
        let timestamp = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
        let cache_path = self
            .cache_dir
            .join("prepare")
            .join(format!("qmclient-setup-{timestamp}.exe"));
        if let Some(parent) = cache_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| ManagerError::Internal(format!("创建下载目录失败：{error}")))?;
        }
        let download = crate::download::download_asset_to_file(
            crate::download::DownloadFileRequest {
                asset_url: &update.asset.asset_url,
                cache_path: &cache_path,
                expected_size: update.asset.size,
                route: settings.network_route.as_ref(),
                candidate_urls: &candidate_urls,
                extra_hosts: &extra_hosts,
            },
            None,
            |_| true,
        )
        .await;
        if let Err(error) = download {
            cleanup_setup_download(&cache_path);
            return Err(error);
        }
        if let Err(error) = crate::download::verify_downloaded_file(
            &cache_path,
            &update.asset.sha256,
            update.asset.size,
        ) {
            cleanup_setup_download(&cache_path);
            return Err(error);
        }
        Ok(cache_path)
    }

    fn register_setup_client(
        &self,
        update: &ClientUpdateCheck,
        target: &std::path::Path,
    ) -> Result<ClientInstallation, ManagerError> {
        let mut client = crate::client_scan::validate_client_dir(target).map_err(|error| {
            ManagerError::Internal(format!("QmClient Setup 安装完成后校验目录失败：{error}"))
        })?;
        if client.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "QmClient Setup 安装完成后客户端结构不完整：{:?}",
                client.health
            )));
        }
        client.client_id = "qmclient".to_string();
        if let Some(entry) = crate::client_catalog::catalog_entry_by_id("qmclient") {
            client.display_name = entry.display_name.to_string();
            client.upstream_url = entry.upstream_url.map(str::to_string);
        }
        client.version = Some(update.latest_version.clone());
        client.install_source = ClientInstallSource::OfficialDownload;
        client.manager_owned = true;
        client.update_policy = crate::models::ClientUpdatePolicy::Notify;
        client.is_default = self.registry.get_default_client()?.is_none();
        client.install_dir = crate::paths::normalize_path_text(target);
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }
}

fn cleanup_setup_download(cache_path: &std::path::Path) {
    let _ = std::fs::remove_file(cache_path);
    let _ = std::fs::remove_file(crate::download::net::part_file_path(cache_path));
}

fn ensure_empty_target(target: &std::path::Path) -> Result<(), ManagerError> {
    if !target.exists() {
        return Ok(());
    }
    if !target.is_dir() {
        return Err(ManagerError::Internal(
            "QmClient 安装目标路径已存在且不是目录。".to_string(),
        ));
    }
    let mut entries = std::fs::read_dir(target)
        .map_err(|error| ManagerError::Internal(format!("无法读取安装目标目录：{error}")))?;
    if entries.next().is_some() {
        return Err(ManagerError::Internal(
            "QmClient 默认安装目录已存在且非空，请先移除旧实例或改用 7z 多实例安装。".to_string(),
        ));
    }
    Ok(())
}

fn run_setup_installer(
    setup_path: &std::path::Path,
    target_dir: &std::path::Path,
) -> Result<(), ManagerError> {
    let mut command = std::process::Command::new(setup_path);
    command.args(crate::app_update::build_setup_args(target_dir));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|error| {
        ManagerError::Internal(format!("启动 QmClient Setup 安装器失败：{error}"))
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
