use crate::error::ManagerError;
use crate::models::{NetworkRouteConfig, UpdateAsset};
use crate::official_releases::{OfficialRelease, OfficialReleaseAsset, STABLE_CHANNEL};
use std::collections::HashMap;
use std::time::Duration;

const DDNET_DOWNLOADS_URL: &str = "https://ddnet.org/downloads/";
const DDNET_SHA256_URL: &str = "https://ddnet.org/downloads/sha256sums.txt";

/// 返回带当前包版本号的 User-Agent 字符串。
fn user_agent() -> String {
    format!("DDNet-Launcher/{}", env!("CARGO_PKG_VERSION"))
}

/// 表示 DDNet 官方下载页解析出的候选资产。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DdnetDownloadAsset {
    /// DDNet 版本号。
    pub version: String,
    /// 当前平台标识。
    pub platform: String,
    /// 资产下载地址。
    pub asset_url: String,
    /// 资产 sha256 摘要。
    pub sha256: String,
    /// 资产大小，官网下载页无法稳定提供时为 1。
    pub size: u64,
}

/// 从 DDNet 官网 HTML 和 sha256sums.txt 中选择当前平台资产。
pub fn select_official_asset_from_text(
    downloads_html: &str,
    sha256sums: &str,
    platform: &str,
) -> Result<Option<DdnetDownloadAsset>, ManagerError> {
    let Some(file_name) = select_newest_platform_file(downloads_html, platform) else {
        return Ok(None);
    };
    let sha256_by_file = parse_sha256sums(sha256sums);
    let sha256 = sha256_by_file.get(&file_name).cloned().ok_or_else(|| {
        ManagerError::Sha256Missing(format!(
            "missing sha256 for DDNet official asset: {file_name}"
        ))
    })?;
    let version = parse_ddnet_version(&file_name).ok_or_else(|| {
        ManagerError::Internal(format!(
            "failed to parse DDNet version from asset: {file_name}"
        ))
    })?;

    Ok(Some(DdnetDownloadAsset {
        version,
        platform: platform.to_string(),
        asset_url: format!("{DDNET_DOWNLOADS_URL}{file_name}"),
        sha256,
        // 官网下载页和 sha256sums 不稳定提供 size；下载阶段仍会按 HTTP
        // Content-Length 与实际文件校验。这里使用 1 表示“非空资产”。
        size: 1,
    }))
}

/// 从 DDNet 官网下载页和 sha256sums.txt 拉取当前平台可校验资产。
pub async fn check_official_download(
    platform: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<Option<DdnetDownloadAsset>, ManagerError> {
    let (downloads_html, sha256sums) = fetch_download_sources(route).await?;
    let Some(mut asset) = select_official_asset_from_text(&downloads_html, &sha256sums, platform)?
    else {
        return Ok(None);
    };
    asset.size =
        crate::official_releases::fetch_official_asset_size(&asset.asset_url, route).await?;
    Ok(Some(asset))
}

/// 解析 DDNet 官网下载页，列出全部稳定的官方历史版本与桌面平台资产。
///
/// 同一版本会合并为一条记录；官网无校验摘要的资产保留 `sha256 = None`，
/// 安装阶段应拒绝自动安装或明确提示用户。
pub fn list_official_releases_from_text(
    downloads_html: &str,
    sha256sums: &str,
) -> Vec<OfficialRelease> {
    let checksums = parse_sha256sums(sha256sums);
    let notes_by_version = extract_release_notes(downloads_html);
    let mut releases: Vec<OfficialRelease> = Vec::new();
    for file_name in extract_candidate_file_names(downloads_html) {
        let Some(version) = parse_ddnet_version(&file_name) else {
            continue;
        };
        // 历史列表仅收录稳定版本；nightly 文件名中的版本段为 "nightly"。
        if !version.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let Some(platform) = ddnet_asset_platform(&file_name) else {
            continue;
        };
        let asset = OfficialReleaseAsset {
            platform: platform.to_string(),
            file_name: file_name.clone(),
            asset_url: format!("{DDNET_DOWNLOADS_URL}{file_name}"),
            sha256: checksums.get(&file_name).cloned(),
            size: None,
        };
        if let Some(release) = releases.iter_mut().find(|item| item.version == version) {
            if !release
                .assets
                .iter()
                .any(|existing| existing.file_name == asset.file_name)
            {
                release.assets.push(asset);
            }
        } else {
            let release_notes = notes_by_version.get(&version).cloned();
            let release_notes_zh =
                crate::official_notes_zh::official_notes_summary("ddnet", &version)
                    .map(str::to_string);
            releases.push(OfficialRelease {
                client_id: "ddnet".to_string(),
                version,
                channel: STABLE_CHANNEL.to_string(),
                source_url: DDNET_DOWNLOADS_URL.to_string(),
                prerelease: false,
                release_notes,
                release_notes_zh,
                assets: vec![asset],
            });
        }
    }
    releases
}

/// 拉取并解析 DDNet 官方历史版本列表。
pub async fn list_official_releases(
    route: Option<&NetworkRouteConfig>,
) -> Result<Vec<OfficialRelease>, ManagerError> {
    let (downloads_html, sha256sums) = fetch_download_sources(route).await?;
    Ok(list_official_releases_from_text(
        &downloads_html,
        &sha256sums,
    ))
}

async fn fetch_download_sources(
    route: Option<&NetworkRouteConfig>,
) -> Result<(String, String), ManagerError> {
    let client = crate::network_route::build_routed_client(
        route,
        Some(Duration::from_secs(15)),
        Some(&user_agent()),
        true,
    )?;
    let downloads_html = fetch_text(&client, DDNET_DOWNLOADS_URL, "DDNet downloads page").await?;
    let sha256sums = fetch_text(&client, DDNET_SHA256_URL, "DDNet sha256sums.txt").await?;
    Ok((downloads_html, sha256sums))
}

/// 将 DDNet 资产文件名映射为统一桌面平台标识。
fn ddnet_asset_platform(file_name: &str) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    if lower.contains("-videorecorder") {
        return None;
    }
    if lower.ends_with("-win-arm64.zip") {
        Some("windows-arm64")
    } else if lower.ends_with("-win64.zip") {
        Some("windows-x86_64")
    } else if lower.ends_with("-win32.zip") {
        Some("windows-x86")
    } else if lower.ends_with("-linux_x86_64.tar.xz") || lower.ends_with("-linux_x86_64.tar.gz") {
        Some("linux-x86_64")
    } else if lower.ends_with("-linux_x86.tar.xz") || lower.ends_with("-linux_x86.tar.gz") {
        Some("linux-x86")
    } else if lower.ends_with("-macos.dmg") || lower.ends_with("-osx.dmg") {
        Some("macos")
    } else {
        None
    }
}

async fn fetch_text(
    client: &reqwest::Client,
    url: &str,
    label: &str,
) -> Result<String, ManagerError> {
    client
        .get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|error| ManagerError::Internal(format!("failed to fetch {label}: {error}")))?
        .text()
        .await
        .map_err(|error| ManagerError::Internal(format!("failed to read {label}: {error}")))
}

/// 从官网下载页的每个版本区块提取 `dlinfo` 里的 Changelog。
fn extract_release_notes(downloads_html: &str) -> HashMap<String, String> {
    let mut notes = HashMap::new();
    for section in downloads_html.split("<h3 id=\"").skip(1) {
        let Some((_id, body)) = section.split_once("\">") else {
            continue;
        };
        let Some(file_name) = extract_candidate_file_names(body).into_iter().next() else {
            continue;
        };
        let Some(version) = parse_ddnet_version(&file_name) else {
            continue;
        };
        let Some((_, dlinfo)) = body.split_once("<div class=\"dlinfo\">") else {
            continue;
        };
        let block = dlinfo.split("</div>").next().unwrap_or_default();
        let lines: Vec<String> = extract_list_item_texts(block);
        if !lines.is_empty() {
            notes.insert(version, lines.join("\n"));
        }
    }
    notes
}

fn extract_list_item_texts(html: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<li") {
        let after = &rest[start + 3..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let content = &after[gt + 1..];
        let Some(end) = content.find("</li>") else {
            break;
        };
        let text = clean_html_text(&content[..end]);
        if !text.is_empty() {
            items.push(text);
        }
        rest = &content[end + 5..];
    }
    items
}

fn clean_html_text(fragment: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for ch in fragment.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_candidate_file_names(downloads_html: &str) -> Vec<String> {
    let mut names = Vec::new();
    for token in downloads_html.split(['"', '\'', '<', '>', ' ', '\n', '\r', '\t']) {
        if let Some(index) = token.find("DDNet-") {
            let candidate = token[index..]
                .trim_start_matches("/downloads/")
                .trim_start_matches("downloads/");
            if is_supported_ddnet_asset(candidate) {
                let file_name = candidate.to_string();
                if !names.contains(&file_name) {
                    names.push(file_name);
                }
            }
        }
    }
    names
}

fn select_newest_platform_file(downloads_html: &str, platform: &str) -> Option<String> {
    extract_candidate_file_names(downloads_html)
        .into_iter()
        .filter(|file_name| asset_matches_platform(file_name, platform))
        .max_by(|left, right| compare_ddnet_asset_versions(left, right))
}

fn is_supported_ddnet_asset(file_name: &str) -> bool {
    file_name.ends_with(".zip") || file_name.ends_with(".tar.xz") || file_name.ends_with(".dmg")
}

fn parse_sha256sums(input: &str) -> HashMap<String, String> {
    let mut checksums = HashMap::new();
    for line in input.lines() {
        let mut parts = line.split_whitespace();
        let Some(digest) = parts.next() else {
            continue;
        };
        let Some(file_name) = parts.next() else {
            continue;
        };
        if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            checksums.insert(
                file_name.trim_start_matches('*').to_string(),
                digest.to_ascii_lowercase(),
            );
        }
    }
    checksums
}

fn asset_matches_platform(file_name: &str, platform: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if platform.starts_with("windows") {
        if platform.contains("arm64") {
            lower.contains("win-arm64")
        } else if platform.contains("x86") && !platform.contains("x86_64") {
            lower.contains("win32")
        } else {
            lower.contains("win64")
        }
    } else if platform.starts_with("linux") {
        if platform.contains("x86_64") || platform == "linux" {
            lower.contains("linux_x86_64")
        } else {
            lower.contains("linux_x86")
        }
    } else if platform.starts_with("macos") || platform == "darwin" {
        lower.contains("macos")
    } else {
        false
    }
}

fn parse_ddnet_version(file_name: &str) -> Option<String> {
    file_name
        .strip_prefix("DDNet-")
        .and_then(|rest| rest.split('-').next())
        .filter(|version| !version.is_empty())
        .map(str::to_string)
}

fn compare_ddnet_asset_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left_version = parse_ddnet_version(left).unwrap_or_default();
    let right_version = parse_ddnet_version(right).unwrap_or_default();
    compare_version_text(&left_version, &right_version)
}

fn compare_version_text(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left_parts = left.split('.').map(parse_version_part);
    let mut right_parts = right.split('.').map(parse_version_part);
    loop {
        match (left_parts.next(), right_parts.next()) {
            (Some(left), Some(right)) if left != right => return left.cmp(&right),
            (Some(_), Some(_)) => {}
            (Some(left), None) if left != 0 => return std::cmp::Ordering::Greater,
            (None, Some(right)) if right != 0 => return std::cmp::Ordering::Less,
            (Some(_), None) | (None, Some(_)) => {}
            (None, None) => return left.cmp(right),
        }
    }
}

fn parse_version_part(part: &str) -> u64 {
    part.parse::<u64>().unwrap_or(0)
}

impl From<DdnetDownloadAsset> for UpdateAsset {
    fn from(asset: DdnetDownloadAsset) -> Self {
        Self {
            platform: asset.platform,
            asset_url: asset.asset_url,
            sha256: asset.sha256,
            size: asset.size,
        }
    }
}

#[cfg(test)]
#[path = "test/ddnet_source.rs"]
mod tests;
