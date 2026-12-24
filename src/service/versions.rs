//! 官方历史版本安装：解析版本索引并安装到受管版本实例目录。

use super::fresh::{install_resolved_package, InstallPackage, InstallProgressMode};
use super::Backend;
use crate::error::ManagerError;
use crate::models::{ClientHealth, ClientInstallation};
use crate::official_releases::{
    current_platform_id, fetch_official_asset_size, fetch_official_releases, select_release_asset,
    supports_official_version_history, OfficialRelease, OfficialReleaseAsset,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 官方版本安装进行中标记的自动释放保护。
struct OfficialInstallGuard(Arc<AtomicBool>);

impl Drop for OfficialInstallGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Backend {
    /// 获取当前平台可用的官方历史版本列表。
    pub async fn list_official_releases(
        &self,
        client_id: &str,
    ) -> Result<Vec<OfficialRelease>, ManagerError> {
        let client_id = crate::client_catalog::normalize_client_id(client_id);
        if !supports_official_version_history(client_id) {
            return Err(ManagerError::NotFound(format!(
                "官方历史版本仅支持 ddnet / teeworlds，当前客户端：{client_id}"
            )));
        }
        let settings = self.load_settings().unwrap_or_default();
        let releases = fetch_official_releases(client_id, settings.network_route.as_ref()).await?;
        let platform = current_platform_id();
        Ok(releases
            .into_iter()
            .filter(|release| {
                release
                    .assets
                    .iter()
                    .any(|asset| asset.platform == platform)
            })
            .collect())
    }

    /// 下载并安装指定官方历史版本到受管实例目录。
    ///
    /// 目标目录固定为 `<data_root>/instances/<client_id>/<version>`；若同版本受管
    /// 实例已健康存在则直接返回，不重复下载。安装包缺少官方 SHA-256 时拒绝自动安装。
    pub async fn install_official_release(
        &self,
        client_id: &str,
        version: &str,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let client_id = crate::client_catalog::normalize_client_id(client_id);
        if !supports_official_version_history(client_id) {
            return Err(ManagerError::NotFound(format!(
                "官方历史版本仅支持 ddnet / teeworlds，当前客户端：{client_id}"
            )));
        }
        let version = version
            .trim()
            .trim_start_matches(['v', 'V'])
            .trim_end_matches("-release");
        validate_version_component(version)?;
        if self.official_install_busy.swap(true, Ordering::AcqRel) {
            return Err(ManagerError::Internal(
                "已有官方版本下载或安装任务进行中，请等待当前任务完成".to_string(),
            ));
        }
        let _guard = OfficialInstallGuard(Arc::clone(&self.official_install_busy));

        if let Some(existing) = self.find_installed_official(client_id, version)? {
            return Ok(existing);
        }

        let settings = self.load_settings().unwrap_or_default();
        let route = settings.network_route.clone();
        let platform = current_platform_id();
        let releases = fetch_official_releases(client_id, route.as_ref()).await?;
        let Some((release, asset)) = select_release_asset(&releases, version, platform) else {
            return Err(ManagerError::NotFound(format!(
                "未找到官方版本 {client_id} {version} 的当前平台（{platform}）安装包"
            )));
        };
        let sha256 = resolve_asset_sha256(client_id, release, asset)?;
        let size = match asset.size {
            Some(size) => size,
            None => fetch_official_asset_size(&asset.asset_url, route.as_ref()).await?,
        };
        let display_name = crate::client_catalog::catalog_entry_by_id(client_id)
            .map(|entry| entry.display_name.to_string())
            .unwrap_or_else(|| client_id.to_string());
        let target_dir = self
            .data_root
            .join("instances")
            .join(client_id)
            .join(&release.version);
        let package = InstallPackage {
            client_id: client_id.to_string(),
            display_name,
            version: release.version.clone(),
            asset_url: asset.asset_url.clone(),
            sha256,
            size,
        };
        install_resolved_package(
            self,
            &target_dir,
            package,
            InstallProgressMode::Official {
                client_id: client_id.to_string(),
                version: release.version.clone(),
            },
        )
        .await
    }

    fn find_installed_official(
        &self,
        client_id: &str,
        version: &str,
    ) -> Result<Option<ClientInstallation>, ManagerError> {
        Ok(self
            .registry
            .list_client_installations()?
            .into_iter()
            .find(|client| {
                client.client_id == client_id
                    && client.version.as_deref() == Some(version)
                    && client.manager_owned
                    && client.health == ClientHealth::Ok
            }))
    }
}

/// 优先使用上游提供的 SHA-256；缺失时查找仓库内置审核校验表。
fn resolve_asset_sha256(
    client_id: &str,
    release: &OfficialRelease,
    asset: &OfficialReleaseAsset,
) -> Result<String, ManagerError> {
    if let Some(sha256) = asset
        .sha256
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(sha256.to_ascii_lowercase());
    }
    if let Some(reviewed) = crate::official_checksums::reviewed_asset_checksum(
        crate::official_checksums::AssetChecksumQuery {
            client_id,
            version: &release.version,
            platform: &asset.platform,
            file_name: &asset.file_name,
            expected_size: asset.size,
        },
    ) {
        return Ok(reviewed.sha256.to_string());
    }
    Err(ManagerError::Sha256Missing(format!(
        "官方 {client_id} {} 资产缺少 SHA-256 校验摘要，且不在内置审核校验表中，已禁用自动安装",
        release.version
    )))
}

/// 版本号只能作为单级目录名，避免路径穿越或平台非法字符。
fn validate_version_component(version: &str) -> Result<(), ManagerError> {
    if version.is_empty()
        || version == "."
        || version == ".."
        || !version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
    {
        return Err(ManagerError::Internal(format!("非法版本号：{version}")));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../test/service_versions.rs"]
mod tests;
