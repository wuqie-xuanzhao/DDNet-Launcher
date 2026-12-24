//! 官方 DDNet / Teeworlds 历史版本索引。
//!
//! 历史版本只维护这两个官方客户端；QmClient / TaterClient 等第三方客户端走各自
//! 最新版本更新链路，不提供历史版本列表。索引只负责解析官方来源的版本与资产，
//! 实际下载仍复用既有下载校验与安装事务。

use crate::error::ManagerError;
use crate::github_release::{GitHubReleaseAsset, GitHubReleaseResponse};
use crate::models::NetworkRouteConfig;
use serde::{Deserialize, Serialize};

/// DDNet 官方客户端标识。
pub const DDNET_CLIENT_ID: &str = "ddnet";
/// Teeworlds 官方客户端标识。
pub const TEEWORLDS_CLIENT_ID: &str = "teeworlds";
/// 官方版本索引中的稳定发布渠道。
pub const STABLE_CHANNEL: &str = "stable";
/// 官方版本索引中的预发布渠道。
pub const PRERELEASE_CHANNEL: &str = "prerelease";

/// 官方发布中的一个历史版本及其平台资产。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfficialRelease {
    /// 客户端标识（`ddnet` / `teeworlds`）。
    pub client_id: String,
    /// 展示与比较使用的版本号。
    pub version: String,
    /// 渠道标识（`stable` / `prerelease`）。
    pub channel: String,
    /// 上游发布或下载页地址。
    pub source_url: String,
    /// 是否为预发布版本。
    pub prerelease: bool,
    /// 官方更新说明原文（通常为英文）。
    #[serde(default)]
    pub release_notes: Option<String>,
    /// 维护者整理的中文摘要或译注。
    #[serde(default)]
    pub release_notes_zh: Option<String>,
    /// 识别出的桌面平台资产。
    #[serde(default)]
    pub assets: Vec<OfficialReleaseAsset>,
}

/// 官方发布中的一个可下载资产。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OfficialReleaseAsset {
    /// 规范化的平台标识（如 `windows-x86_64`、`linux-x86_64`）。
    pub platform: String,
    /// 官方文件名。
    pub file_name: String,
    /// 下载地址。
    pub asset_url: String,
    /// 官方校验摘要；上游未提供时为 `None`。
    pub sha256: Option<String>,
    /// 文件大小；来源未提供时为 `None`。
    pub size: Option<u64>,
}

/// 是否允许为该客户端提供官方历史版本列表。
///
/// 仅 DDNet 与 Teeworlds 官方客户端支持；第三方客户端统一返回 `false`。
pub fn supports_official_version_history(client_id: &str) -> bool {
    matches!(
        crate::client_catalog::normalize_client_id(client_id),
        DDNET_CLIENT_ID | TEEWORLDS_CLIENT_ID
    )
}

/// 拉取指定官方客户端的历史版本列表。
pub async fn fetch_official_releases(
    client_id: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<Vec<OfficialRelease>, ManagerError> {
    match crate::client_catalog::normalize_client_id(client_id) {
        DDNET_CLIENT_ID => crate::ddnet_source::list_official_releases(route).await,
        TEEWORLDS_CLIENT_ID => {
            let releases =
                crate::github_release::fetch_github_releases("teeworlds", "teeworlds", route)
                    .await?;
            Ok(releases_from_github(
                TEEWORLDS_CLIENT_ID,
                &releases,
                TEEWORLDS_RELEASES_URL,
            ))
        }
        other => Err(ManagerError::NotFound(format!(
            "官方历史版本仅支持 ddnet / teeworlds，当前客户端：{other}"
        ))),
    }
}

const TEEWORLDS_RELEASES_URL: &str = "https://github.com/teeworlds/teeworlds/releases";

/// 从官方版本列表中选出指定版本与平台的可下载资产。
pub fn select_release_asset<'a>(
    releases: &'a [OfficialRelease],
    version: &str,
    platform: &str,
) -> Option<(&'a OfficialRelease, &'a OfficialReleaseAsset)> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    releases
        .iter()
        .find(|release| release.version == version)
        .and_then(|release| {
            release
                .assets
                .iter()
                .find(|asset| asset.platform == platform)
                .map(|asset| (release, asset))
        })
}

/// 当前平台标识，与更新源和官方资产匹配规则一致。
pub fn current_platform_id() -> &'static str {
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

/// 查询官方发布资产大小，用于下载前校验与进度展示。
pub(crate) async fn fetch_official_asset_size(
    asset_url: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<u64, ManagerError> {
    let client = crate::network_route::build_routed_client(
        route,
        Some(std::time::Duration::from_secs(15)),
        Some(&format!("DDNet-Launcher/{}", env!("CARGO_PKG_VERSION"))),
        true,
    )?;
    let head = client.head(asset_url).send().await.map_err(|error| {
        ManagerError::ManifestUnreachable(format!("failed to fetch official asset size: {error}"))
    })?;
    if head.status().is_success() {
        if let Some(size) = head.content_length().filter(|size| *size > 0) {
            return Ok(size);
        }
    }
    // 部分官方源的重定向 CDN 不支持 HEAD 或省略 Content-Length，改用单字节范围请求。
    let response = client
        .get(asset_url)
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|error| {
            ManagerError::ManifestUnreachable(format!(
                "failed to probe official asset size: {error}"
            ))
        })?;
    if let Some(total) = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range_total)
    {
        return Ok(total);
    }
    response
        .content_length()
        .filter(|size| *size > 0)
        .ok_or_else(|| {
            ManagerError::Internal("official asset is missing Content-Length".to_string())
        })
}

/// 从 `Content-Range: bytes 0-0/12345` 提取文件总大小。
pub(crate) fn parse_content_range_total(value: &str) -> Option<u64> {
    value
        .rsplit_once('/')
        .and_then(|(_, total)| total.trim().parse::<u64>().ok())
        .filter(|total| *total > 0)
}

/// 将 GitHub Release 列表转换为官方版本索引（当前用于 Teeworlds）。
pub fn releases_from_github(
    client_id: &str,
    releases: &[GitHubReleaseResponse],
    source_url: &str,
) -> Vec<OfficialRelease> {
    releases
        .iter()
        .filter_map(|release| release_from_github(client_id, release, source_url))
        .collect()
}

fn release_from_github(
    client_id: &str,
    release: &GitHubReleaseResponse,
    source_url: &str,
) -> Option<OfficialRelease> {
    let version = normalize_release_version(client_id, &release.tag_name);
    if version.is_empty() {
        return None;
    }
    let release_notes = release
        .body
        .as_deref()
        .unwrap_or_default()
        .replace("\r\n", "\n")
        .trim()
        .to_string();
    let release_notes = (!release_notes.is_empty()).then_some(release_notes);
    let release_notes_zh =
        crate::official_notes_zh::official_notes_summary(client_id, &version).map(str::to_string);
    let assets: Vec<OfficialReleaseAsset> =
        release.assets.iter().filter_map(github_asset).collect();
    if assets.is_empty() {
        return None;
    }
    Some(OfficialRelease {
        client_id: client_id.to_string(),
        version,
        channel: if release.prerelease {
            PRERELEASE_CHANNEL.to_string()
        } else {
            STABLE_CHANNEL.to_string()
        },
        source_url: if release.html_url.trim().is_empty() {
            source_url.to_string()
        } else {
            release.html_url.clone()
        },
        prerelease: release.prerelease,
        release_notes,
        release_notes_zh,
        assets,
    })
}

fn normalize_release_version(client_id: &str, tag_name: &str) -> String {
    let mut version = tag_name.trim().trim_start_matches(['v', 'V']);
    if client_id == TEEWORLDS_CLIENT_ID {
        version = version.trim_end_matches("-release");
    }
    version.to_string()
}

fn github_asset(asset: &GitHubReleaseAsset) -> Option<OfficialReleaseAsset> {
    let platform = github_asset_platform(&asset.name)?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    Some(OfficialReleaseAsset {
        platform: platform.to_string(),
        file_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        sha256,
        size: (asset.size > 0).then_some(asset.size),
    })
}

/// 按 Teeworlds / 通用 GitHub 发布资产命名推断桌面平台。
fn github_asset_platform(file_name: &str) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    if lower.contains("-src.") {
        return None;
    }
    if lower.ends_with("-win-arm64.zip") {
        Some("windows-arm64")
    } else if lower.ends_with("-win64.zip") {
        Some("windows-x86_64")
    } else if lower.ends_with("-win32.zip") {
        Some("windows-x86")
    } else if lower.ends_with("-linux_x86_64.tar.gz") || lower.ends_with("-linux_x86_64.tar.xz") {
        Some("linux-x86_64")
    } else if lower.ends_with("-linux_x86.tar.gz") || lower.ends_with("-linux_x86.tar.xz") {
        Some("linux-x86")
    } else if lower.ends_with("-osx.dmg") || lower.ends_with("-macos.dmg") {
        Some("macos")
    } else {
        None
    }
}

#[cfg(test)]
#[path = "test/official_releases.rs"]
mod tests;
