//! 官方历史版本安装：解析版本索引并安装到受管版本实例目录。

use super::fresh::{install_resolved_package, InstallPackage, InstallProgressMode};
use super::Backend;
use crate::error::ManagerError;
use crate::models::{
    ClientHealth, ClientInstallation, ClientUpdateCheck, UpdateAction, UpdateAsset,
    UpdateCheckReason, UpdateSourceKind,
};
use crate::official_releases::{
    current_platform_id, fetch_official_asset_size, fetch_official_releases, select_release_asset,
    supports_official_version_history, OfficialRelease, OfficialReleaseAsset,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// 官方版本索引缓存有效期：6 小时。
pub(super) const RELEASE_CACHE_TTL_SECS: u64 = 6 * 60 * 60;

/// 写入本地缓存的官方版本索引。
#[derive(Debug, Deserialize, Serialize)]
pub(super) struct OfficialReleaseCache {
    /// 缓存写入时的 Unix 时间戳（秒）。
    pub(super) fetched_at: u64,
    /// 官方版本列表。
    pub(super) releases: Vec<OfficialRelease>,
}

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
        let cache_path = release_cache_path(&self.data_root, client_id);
        let now = now_unix_secs();
        if let Some(cache) = read_release_cache(&cache_path) {
            if release_cache_is_fresh(cache.fetched_at, now) {
                return Ok(filter_releases_for_platform(cache.releases));
            }
        }
        let settings = self.load_settings().unwrap_or_default();
        match fetch_official_releases(client_id, settings.network_route.as_ref()).await {
            Ok(releases) => {
                if !releases.is_empty() {
                    let cache = OfficialReleaseCache {
                        fetched_at: now,
                        releases: releases.clone(),
                    };
                    let _ = write_release_cache(&cache_path, &cache);
                }
                Ok(filter_releases_for_platform(releases))
            }
            Err(error) => {
                // 网络或 GitHub 限流失败时回退到过期缓存，但仍保留原始错误信息用于无缓存场景。
                if let Some(cache) = read_release_cache(&cache_path) {
                    return Ok(filter_releases_for_platform(cache.releases));
                }
                Err(error)
            }
        }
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

/// 从官方版本索引构造更新检查结果。
///
/// 稳定渠道（stable）优先选择非预发布版本；预览渠道（preview）优先选择预发布版本，
/// 没有时回退到最新一条；其他渠道（包括已移除的 nightly）返回无可用版本。
/// 当前版本缺失时按需要更新处理，与通用更新检查语义一致。
pub(super) fn official_update_check(
    client_id: &str,
    channel: &str,
    current_version: Option<&str>,
    releases: &[OfficialRelease],
) -> ClientUpdateCheck {
    let normalized = crate::client_catalog::normalize_client_id(client_id);
    let source_kind = if normalized == crate::official_releases::DDNET_CLIENT_ID {
        UpdateSourceKind::DdnetOfficial
    } else {
        UpdateSourceKind::GithubRelease
    };
    if channel == "preview" && normalized != "qmclient" {
        return official_no_release_check(
            OfficialCheckBase {
                normalized,
                channel,
                current_version,
                source_kind,
            },
            "预览版渠道仅支持 QmClient。".to_string(),
        );
    }
    let Some(release) = select_official_update_release(releases, channel) else {
        let message = if matches!(channel, "stable" | "preview") {
            "官方版本索引中没有可用版本。".to_string()
        } else {
            format!("不支持的更新渠道：{channel}（仅支持 stable / preview）。")
        };
        return official_no_release_check(
            OfficialCheckBase {
                normalized,
                channel,
                current_version,
                source_kind,
            },
            message,
        );
    };
    let Some(asset) = release
        .assets
        .iter()
        .find(|asset| asset.platform == current_platform_id())
        .or_else(|| release.assets.first())
    else {
        return official_no_asset_check(
            OfficialCheckBase {
                normalized,
                channel,
                current_version,
                source_kind,
            },
            &release.version,
        );
    };
    let needs_update = crate::version::is_update_needed(current_version, &release.version);
    ClientUpdateCheck {
        client_id: normalized.to_string(),
        channel: channel.to_string(),
        current_version: current_version.map(str::to_string),
        latest_version: release.version.clone(),
        asset: UpdateAsset {
            platform: asset.platform.clone(),
            asset_url: asset.asset_url.clone(),
            sha256: asset.sha256.clone().unwrap_or_default(),
            size: asset.size.unwrap_or(0),
        },
        needs_update,
        source_kind,
        action: if needs_update {
            UpdateAction::Download
        } else {
            UpdateAction::None
        },
        action_url: None,
        message: Some("来自官方版本索引。".to_string()),
        reason: UpdateCheckReason::None,
    }
}

struct OfficialCheckBase<'a> {
    normalized: &'a str,
    channel: &'a str,
    current_version: Option<&'a str>,
    source_kind: UpdateSourceKind,
}

fn official_no_release_check(base: OfficialCheckBase<'_>, message: String) -> ClientUpdateCheck {
    ClientUpdateCheck {
        client_id: base.normalized.to_string(),
        channel: base.channel.to_string(),
        current_version: base.current_version.map(str::to_string),
        latest_version: String::new(),
        asset: empty_official_asset(),
        needs_update: false,
        source_kind: base.source_kind,
        action: UpdateAction::None,
        action_url: None,
        message: Some(message),
        reason: UpdateCheckReason::NoReleaseForChannel,
    }
}

fn official_no_asset_check(base: OfficialCheckBase<'_>, latest_version: &str) -> ClientUpdateCheck {
    ClientUpdateCheck {
        client_id: base.normalized.to_string(),
        channel: base.channel.to_string(),
        current_version: base.current_version.map(str::to_string),
        latest_version: latest_version.to_string(),
        asset: empty_official_asset(),
        needs_update: false,
        source_kind: base.source_kind,
        action: UpdateAction::None,
        action_url: None,
        message: Some("该官方版本没有当前平台可用的安装包。".to_string()),
        reason: UpdateCheckReason::NoAssetForPlatform,
    }
}

fn empty_official_asset() -> UpdateAsset {
    UpdateAsset {
        platform: current_platform_id().to_string(),
        asset_url: String::new(),
        sha256: String::new(),
        size: 0,
    }
}

/// 按渠道选出最新官方版本，不依赖上游返回顺序。
fn select_official_update_release<'a>(
    releases: &'a [OfficialRelease],
    channel: &str,
) -> Option<&'a OfficialRelease> {
    let prefer_prerelease = match channel {
        "stable" => false,
        "preview" => true,
        _ => return None,
    };
    let mut preferred = releases
        .iter()
        .filter(|release| release.prerelease == prefer_prerelease);
    let mut best = preferred.next();
    for release in preferred {
        if best.is_none_or(|current| {
            crate::version::is_update_needed(Some(&current.version), &release.version)
        }) {
            best = Some(release);
        }
    }
    best
}

/// 生成指定官方客户端的版本索引缓存路径。
pub(super) fn release_cache_path(data_root: &Path, client_id: &str) -> PathBuf {
    data_root
        .join("cache")
        .join(format!("official_releases_{client_id}.json"))
}

/// 读取本地官方版本索引缓存，文件缺失或损坏时返回 `None`。
pub(super) fn read_release_cache(path: &Path) -> Option<OfficialReleaseCache> {
    let content = std::fs::read_to_string(path).ok()?;
    let cache: OfficialReleaseCache = serde_json::from_str(&content).ok()?;
    if cache.releases.is_empty() {
        return None;
    }
    Some(cache)
}

/// 原子写入本地官方版本索引缓存。
pub(super) fn write_release_cache(
    path: &Path,
    cache: &OfficialReleaseCache,
) -> Result<(), ManagerError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create release cache dir: {error}"))
        })?;
    }
    let content = serde_json::to_string_pretty(cache).map_err(|error| {
        ManagerError::Internal(format!("failed to serialize release cache: {error}"))
    })?;
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&tmp, content).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        ManagerError::Internal(format!("failed to write release cache: {error}"))
    })?;
    std::fs::rename(&tmp, path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        ManagerError::Internal(format!("failed to replace release cache: {error}"))
    })
}

/// 判断版本索引缓存是否仍在有效期内。
pub(super) fn release_cache_is_fresh(fetched_at: u64, now: u64) -> bool {
    fetched_at <= now && now.saturating_sub(fetched_at) < RELEASE_CACHE_TTL_SECS
}

/// 过滤出当前平台存在可用资产的版本。
pub(super) fn filter_releases_for_platform(releases: Vec<OfficialRelease>) -> Vec<OfficialRelease> {
    let platform = current_platform_id();
    releases
        .into_iter()
        .filter(|release| {
            release
                .assets
                .iter()
                .any(|asset| asset.platform == platform)
        })
        .collect()
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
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
