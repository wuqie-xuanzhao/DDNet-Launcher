use crate::client_catalog::ClientCatalogEntry;
use crate::error::ManagerError;
use crate::models::{NetworkRouteConfig, UpdateAsset};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const GITHUB_API_BASE: &str = "https://api.github.com/repos";

/// 返回带当前包版本号的 User-Agent 字符串。
fn user_agent() -> String {
    format!("DDNet-Launcher/{}", env!("CARGO_PKG_VERSION"))
}

/// 构造 GitHub API GET 请求；检测到环境变量 Token 时附带认证以提升配额。
fn github_api_get(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    let request = client
        .get(url)
        .header("Accept", "application/vnd.github+json");
    match std::env::var("GITHUB_TOKEN").or_else(|_| std::env::var("GH_TOKEN")) {
        Ok(token) if !token.trim().is_empty() => request.bearer_auth(token.trim()),
        _ => request,
    }
}

/// 校验 GitHub API 响应状态；非 2xx 时构造限流或 HTTP 错误提示。
async fn ensure_github_success(
    response: reqwest::Response,
) -> Result<reqwest::Response, ManagerError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let remaining = header("x-ratelimit-remaining");
    let reset_unix = header("x-ratelimit-reset").and_then(|value| value.parse::<u64>().ok());
    let retry_after = header("retry-after").and_then(|value| value.parse::<u64>().ok());
    let body = response.text().await.unwrap_or_default();
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    Err(ManagerError::ManifestUnreachable(
        github_http_error_message(
            GitHubHttpFailure {
                status: status.as_u16(),
                rate_limit_remaining: remaining.as_deref(),
                reset_unix,
                retry_after_secs: retry_after,
                body: &body,
            },
            now_unix,
        ),
    ))
}

/// GitHub API 非 2xx 响应摘要。
struct GitHubHttpFailure<'a> {
    status: u16,
    rate_limit_remaining: Option<&'a str>,
    reset_unix: Option<u64>,
    retry_after_secs: Option<u64>,
    body: &'a str,
}

/// 根据 HTTP 状态和 GitHub 响应头生成可读错误文案。
fn github_http_error_message(failure: GitHubHttpFailure<'_>, now_unix: u64) -> String {
    let GitHubHttpFailure {
        status,
        rate_limit_remaining,
        reset_unix,
        retry_after_secs,
        body,
    } = failure;
    let body_lower = body.to_ascii_lowercase();
    let rate_limited = status == 429
        || rate_limit_remaining == Some("0")
        || retry_after_secs.is_some_and(|_| status == 403 || status == 429)
        || body_lower.contains("rate limit")
        || body_lower.contains("secondary rate");
    if rate_limited {
        let wait_secs = reset_unix
            .and_then(|reset| reset.checked_sub(now_unix))
            .or(retry_after_secs);
        let wait_hint = match wait_secs {
            Some(secs) if secs > 0 => format!("，约 {} 分钟后重置", secs.div_ceil(60)),
            _ => String::new(),
        };
        let quota = if rate_limit_remaining == Some("0") {
            "未认证配额（每小时 60 次）已用尽"
        } else {
            "请求频率受限"
        };
        return format!(
            "GitHub API 限流（HTTP {status}）：{quota}{wait_hint}。可稍后重试，或设置环境变量 GITHUB_TOKEN 提高配额。"
        );
    }
    let summary = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let suffix = if summary.is_empty() {
        String::new()
    } else {
        let short: String = summary.chars().take(120).collect();
        format!("：{short}")
    };
    format!("GitHub API 请求失败（HTTP {status}）{suffix}")
}

/// 表示 GitHub API 返回的 Release 数据结构。
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GitHubReleaseResponse {
    /// 发布的 tag 名称（如 v0.1.0）。
    pub tag_name: String,
    /// 发布的网页 HTML URL。
    pub html_url: String,
    /// 发布的更新说明正文。
    pub body: Option<String>,
    /// 发布中附带的资产列表。
    pub assets: Vec<GitHubReleaseAsset>,
    /// 是否为预发布。GitHub `/releases/latest` 自动排除 prerelease；
    /// preview 通道通过 `/releases?per_page=100` 筛选 prerelease 候选。
    #[serde(default)]
    pub prerelease: bool,
    /// 是否为未发布草稿；预览候选必须过滤 draft。
    #[serde(default)]
    pub draft: bool,
}

/// 表示 GitHub Release 中的一个资产项。
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GitHubReleaseAsset {
    /// 资产名称。
    pub name: String,
    /// 资产的浏览器下载链接。
    pub browser_download_url: String,
    /// 资产文件的大小（字节）。
    pub size: u64,
    /// 资产的 sha256 散列校验值，如果存在的话。
    #[serde(default)]
    pub digest: Option<String>,
}

/// 表示 GitHub Release 更新检查结果。
pub enum GitHubReleaseCheck {
    /// 找到了可自动下载并校验的资产。
    Download {
        /// 最新版本。
        version: String,
        /// 可下载资产。
        asset: UpdateAsset,
    },
    /// 找到了平台资产，但缺少 sha256，必须手动处理。
    Manual {
        /// 最新版本。
        version: String,
        /// 手动下载提示。
        message: String,
    },
}

struct ReleaseSelection {
    platform: String,
    /// 已规范化的版本号。stable 与 preview 都保留 tag 规范化后的真实版本
    /// （如 `4.1` 或 `4.1-preview.3`），不再生成日期版本。
    version: String,
    asset: GitHubReleaseAsset,
}

/// 从 GitHub 获取最新的 release 数据，并通过本地代理隧道（如已配置）访问。
pub async fn fetch_latest_github_release(
    owner: &str,
    repo: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<GitHubReleaseResponse, ManagerError> {
    let url = format!("{GITHUB_API_BASE}/{owner}/{repo}/releases/latest");
    let client = crate::network_route::build_routed_client(
        route,
        Some(Duration::from_secs(15)),
        Some(&user_agent()),
        true,
    )?;

    let response = github_api_get(&client, &url)
        .send()
        .await
        .map_err(|error| {
            ManagerError::ManifestUnreachable(format!("failed to fetch GitHub release: {error}"))
        })?;
    let response = ensure_github_success(response).await?;
    let response = response
        .json::<GitHubReleaseResponse>()
        .await
        .map_err(|error| {
            ManagerError::Internal(format!("failed to parse GitHub release: {error}"))
        })?;

    Ok(response)
}

/// 从 GitHub 分页接口拉取 release 列表（含历史版本与 prerelease）。
///
/// 单次请求最多 100 条，足以覆盖官方 Teeworlds 的发布历史；未认证请求受限流约束，
/// 调用方应缓存结果，避免每次打开版本列表都重新请求。
pub async fn fetch_github_releases(
    owner: &str,
    repo: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<Vec<GitHubReleaseResponse>, ManagerError> {
    let url = format!("{GITHUB_API_BASE}/{owner}/{repo}/releases?per_page=100");
    let client = crate::network_route::build_routed_client(
        route,
        Some(Duration::from_secs(15)),
        Some(&user_agent()),
        true,
    )?;

    let response = github_api_get(&client, &url)
        .send()
        .await
        .map_err(|error| {
            ManagerError::ManifestUnreachable(format!(
                "failed to fetch GitHub release list: {error}"
            ))
        })?;
    let response = ensure_github_success(response).await?;
    let response = response
        .json::<Vec<GitHubReleaseResponse>>()
        .await
        .map_err(|error| {
            ManagerError::Internal(format!("failed to parse GitHub release list: {error}"))
        })?;

    Ok(response)
}

/// QmClient 版本比较键：核心段、是否稳定版、预览编号。
type QmClientVersionKey = ([i32; 4], bool, i32);

/// 解析 QmClient 版本号为可比较的键：核心版本段、是否稳定版、预览编号。
///
/// 规则与 QmClient 客户端自身版本解析一致：
/// - 允许 `X.Y` 或 `X.Y-preview.N`（调用方已去掉 `v` 前缀）；
/// - 稳定版核心段允许 1..=4 段，预览版必须恰好两段且 N 不含前导零；
/// - 同核心版本下稳定版大于预览版，预览版之间按 N 数值比较。
///
/// 返回 `None` 表示不是可比较的 QmClient 版本。
fn qmclient_version_key(version: &str) -> Option<QmClientVersionKey> {
    if version.is_empty() || version.len() >= 32 {
        return None;
    }
    let (base, preview) = match version.split_once("-preview.") {
        Some((base, number)) => {
            if number.is_empty()
                || number.starts_with('0')
                || !number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            let number = number.parse::<i32>().ok()?;
            (base, Some(number))
        }
        None => (version, None),
    };
    let parts: Vec<_> = base.split('.').collect();
    if parts.is_empty()
        || parts.len() > 4
        || (preview.is_some() && parts.len() != 2)
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let mut core = [0_i32; 4];
    for (index, part) in parts.into_iter().enumerate() {
        core[index] = part.parse::<i32>().ok()?;
    }
    Some((core, preview.is_none(), preview.unwrap_or(0)))
}

/// 从 release 列表中选择版本最高的 QmClient prerelease 候选。
///
/// 保留规范化后的真实 tag 版本（如 `4.1-preview.3`），不生成日期版本。
/// 草稿（draft）与稳定 release 均不进入预览候选。
fn select_preview_release(
    releases: Vec<GitHubReleaseResponse>,
) -> Option<(GitHubReleaseResponse, String)> {
    let mut best: Option<(QmClientVersionKey, GitHubReleaseResponse, String)> = None;
    for release in releases {
        if release.draft || !release.prerelease {
            continue;
        }
        let version = normalize_release_version(&release.tag_name);
        let Some(key) = qmclient_version_key(&version) else {
            continue;
        };
        if best.as_ref().is_none_or(|(best_key, _, _)| key > *best_key) {
            best = Some((key, release, version));
        }
    }
    best.map(|(_, release, version)| (release, version))
}

/// 按更新通道（stable/preview）检查 GitHub Release 并选择当前平台可校验资产。
///
/// - `stable`：走 `/releases/latest`，版本号用 `normalize_release_version(tag_name)`。
/// - `preview`：仅当 catalog 声明 `supports_preview` 时走
///   `/releases?per_page=100`，筛选 `prerelease == true` 且版本可解析为
///   QmClient 版本（`X.Y` 或 `X.Y-preview.N`）的 release，选版本最高者并保留
///   规范化后的真实版本；没有可用候选时返回 `None`。
/// - 其他通道（包括已移除的 `nightly`）返回错误。
pub async fn check_release_by_channel(
    entry: &ClientCatalogEntry,
    platform: &str,
    channel: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<Option<GitHubReleaseCheck>, ManagerError> {
    check_release_by_channel_query(ReleaseChannelQuery {
        entry,
        platform,
        channel,
        route,
        preferred_asset: None,
    })
    .await
}

/// 按渠道检查 GitHub Release 的查询参数。
pub struct ReleaseChannelQuery<'a> {
    /// 客户端 catalog 条目。
    pub entry: &'a ClientCatalogEntry,
    /// 目标平台标识。
    pub platform: &'a str,
    /// 发布渠道（stable / preview）。
    pub channel: &'a str,
    /// 可选网络路由。
    pub route: Option<&'a NetworkRouteConfig>,
    /// 可选按安装形态指定的优先资产名。
    pub preferred_asset: Option<&'a str>,
}

/// 按渠道检查 GitHub Release，并允许按安装形态指定优先资产名。
pub async fn check_release_by_channel_query(
    query: ReleaseChannelQuery<'_>,
) -> Result<Option<GitHubReleaseCheck>, ManagerError> {
    let ReleaseChannelQuery {
        entry,
        platform,
        channel,
        route,
        preferred_asset,
    } = query;
    let crate::client_catalog::UpdateSourceDescriptor::GithubRelease {
        owner,
        repo,
        supports_preview,
        ..
    } = entry.update_source
    else {
        return Ok(None);
    };

    let (release, version) = match channel {
        "stable" => {
            let release = fetch_latest_github_release(owner, repo, route).await?;
            let version = normalize_release_version(&release.tag_name);
            (release, version)
        }
        "preview" => {
            if !supports_preview {
                return Ok(None);
            }
            let releases = fetch_github_releases(owner, repo, route).await?;
            let Some((release, version)) = select_preview_release(releases) else {
                return Ok(None);
            };
            (release, version)
        }
        other => {
            // fail-fast：未知 channel 直接报错，避免静默走 stable 掩盖前端契约违规。
            // 当前后端通道为 "stable"/"preview"，其他值属于调用方 bug。
            return Err(ManagerError::Internal(format!(
                "unsupported channel: {other}"
            )));
        }
    };

    let digests = fetch_expanded_assets_digests(owner, repo, &release.tag_name, route)
        .await
        .unwrap_or_default();

    select_release_asset(ReleaseAssetSelection {
        entry,
        platform,
        release,
        version,
        digests: &digests,
        preferred_asset,
    })
}

/// `select_release_asset` 的参数包，避免函数参数超过 4 个。
struct ReleaseAssetSelection<'a> {
    entry: &'a ClientCatalogEntry,
    platform: &'a str,
    release: GitHubReleaseResponse,
    version: String,
    digests: &'a HashMap<String, String>,
    preferred_asset: Option<&'a str>,
}

fn select_release_asset(
    selection: ReleaseAssetSelection<'_>,
) -> Result<Option<GitHubReleaseCheck>, ManagerError> {
    let patterns = asset_patterns_for_platform(selection.entry, selection.platform);
    if patterns.is_empty() {
        return Ok(None);
    }

    // 调用方安装形态指定的首选资产优先，其次按 catalog 声明的顺序查找；
    // 不依赖 GitHub release.assets 的返回顺序。
    let preferred = selection
        .preferred_asset
        .filter(|name| patterns.contains(name))
        .and_then(|name| {
            selection
                .release
                .assets
                .iter()
                .find(|asset| asset.name == name)
                .cloned()
        });
    let Some(asset) = preferred.or_else(|| {
        patterns.iter().copied().find_map(|pattern| {
            selection
                .release
                .assets
                .iter()
                .find(|asset| asset.name == pattern)
                .cloned()
        })
    }) else {
        return Ok(None);
    };

    build_update_asset(
        ReleaseSelection {
            platform: selection.platform.to_string(),
            version: selection.version,
            asset,
        },
        selection.digests,
    )
}

fn build_update_asset(
    selection: ReleaseSelection,
    digests: &HashMap<String, String>,
) -> Result<Option<GitHubReleaseCheck>, ManagerError> {
    // version 已由调用方规范化（stable/preview 均保留 release tag 的真实版本）。
    let version = selection.version;
    // 优先用 expanded_assets 的 digest（标准 release API 默认不返回），回退到 asset.digest
    let sha256 = digests.get(&selection.asset.name).cloned().or_else(|| {
        selection
            .asset
            .digest
            .as_deref()
            .and_then(parse_github_sha256_digest)
    });
    let Some(sha256) = sha256 else {
        return Ok(Some(GitHubReleaseCheck::Manual {
            version,
            message: "更新资产缺少 sha256，自动安装已禁用，请打开 Release 页面手动下载。"
                .to_string(),
        }));
    };

    Ok(Some(GitHubReleaseCheck::Download {
        version,
        asset: UpdateAsset {
            platform: selection.platform,
            asset_url: selection.asset.browser_download_url,
            sha256,
            size: selection.asset.size,
        },
    }))
}

fn asset_patterns_for_platform(
    entry: &ClientCatalogEntry,
    platform: &str,
) -> &'static [&'static str] {
    let crate::client_catalog::UpdateSourceDescriptor::GithubRelease {
        windows_assets,
        windows_arm64_assets,
        macos_assets,
        linux_assets,
        ..
    } = entry.update_source
    else {
        return &[];
    };

    if platform.starts_with("windows") {
        if platform.contains("arm64") || platform.contains("aarch64") {
            windows_arm64_assets
        } else {
            windows_assets
        }
    } else if platform.starts_with("macos") || platform == "darwin" {
        macos_assets
    } else if platform.starts_with("linux") {
        linux_assets
    } else {
        &[]
    }
}

fn parse_github_sha256_digest(input: &str) -> Option<String> {
    let value = input.trim();
    let digest = value.strip_prefix("sha256:").unwrap_or(value);
    if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(digest.to_ascii_lowercase())
    } else {
        None
    }
}

/// 从 GitHub expanded_assets HTML 片段解析 asset 名到 sha256 digest 的映射。
///
/// expanded_assets 端点返回 HTML（非 JSON），digest 只出现在每个 asset 的
/// `clipboard-copy` 元素属性对里：`aria-label="Copy to clipboard digest for {name}"`
/// 配 `value="sha256:{digest}"`。这里用稳定属性锚点做轻量解析，避免引入 HTML 依赖。
pub fn parse_expanded_assets_digests(html: &str) -> HashMap<String, String> {
    const LABEL_PREFIX: &str = "aria-label=\"Copy to clipboard digest for ";
    const VALUE_PREFIX: &str = "value=\"sha256:";

    let mut map = HashMap::new();
    for chunk in html.split(LABEL_PREFIX) {
        // LABEL_PREFIX 后紧跟 asset 名，到第一个 "
        let Some((name, _)) = chunk.split_once('"') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.contains('<') || name.contains('>') {
            continue;
        }
        // 同一 chunk 内找 value="sha256:..."，取 64 位十六进制
        let Some(pos) = chunk.find(VALUE_PREFIX) else {
            continue;
        };
        let after = &chunk[pos + VALUE_PREFIX.len()..];
        let digest: String = after.chars().take(64).collect();
        if digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()) {
            map.insert(name.to_string(), digest.to_ascii_lowercase());
        }
    }
    map
}

/// 拉取 GitHub expanded_assets 页面并解析 asset 名到 sha256 digest 的映射。
///
/// expanded_assets 端点 `https://github.com/{owner}/{repo}/releases/expanded_assets/{tag}`
/// 返回 HTML，包含标准 release API 不提供的 digest。失败时调用方应回退空映射，
/// 不应阻塞更新检查主流程。
async fn fetch_expanded_assets_digests(
    owner: &str,
    repo: &str,
    tag: &str,
    route: Option<&NetworkRouteConfig>,
) -> Result<HashMap<String, String>, ManagerError> {
    let url = format!("https://github.com/{owner}/{repo}/releases/expanded_assets/{tag}");
    let client = crate::network_route::build_routed_client(
        route,
        Some(Duration::from_secs(15)),
        Some(&user_agent()),
        true,
    )?;

    let html = client.get(&url).send().await.map_err(|error| {
        ManagerError::ManifestUnreachable(format!("failed to fetch expanded-assets: {error}"))
    })?;
    let html = ensure_github_success(html)
        .await?
        .text()
        .await
        .map_err(|error| {
            ManagerError::Internal(format!("failed to read expanded-assets body: {error}"))
        })?;

    Ok(parse_expanded_assets_digests(&html))
}

fn normalize_release_version(tag_name: &str) -> String {
    tag_name.trim_start_matches(['v', 'V']).to_string()
}

#[cfg(test)]
#[path = "test/github_release.rs"]
mod tests;
