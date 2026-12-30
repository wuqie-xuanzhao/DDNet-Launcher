use std::collections::HashMap;

use super::{
    asset_patterns_for_platform, build_update_asset, check_release_by_channel,
    github_http_error_message, normalize_release_version, parse_expanded_assets_digests,
    parse_github_sha256_digest, select_preview_release, select_release_asset, GitHubHttpFailure,
    GitHubReleaseAsset, GitHubReleaseCheck, GitHubReleaseResponse, ReleaseAssetSelection,
    ReleaseSelection,
};
use crate::client_catalog::catalog_entry_by_id;

const TEST_DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn parses_github_sha256_digest() {
    let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    assert_eq!(
        parse_github_sha256_digest(&format!("sha256:{digest}")),
        Some(digest.to_string())
    );
    assert_eq!(parse_github_sha256_digest(digest), Some(digest.to_string()));
    assert!(parse_github_sha256_digest("sha256:not-valid").is_none());
}

#[test]
fn normalizes_release_version_prefix() {
    assert_eq!(normalize_release_version("v2.62.4"), "2.62.4");
    assert_eq!(normalize_release_version("V10.8.7"), "10.8.7");
    assert_eq!(normalize_release_version("19.8.2"), "19.8.2");
}

#[test]
fn parse_expanded_assets_digests_maps_asset_name_to_sha256() {
    // GitHub expanded_assets 端点返回的 HTML 片段结构（脱敏简化）。
    // digest 只出现在 clipboard-copy 元素的 aria-label + value 属性对里。
    let html = r#"
        <li>
            <a href="/o/r/releases/download/v1/QmClient-windows.zip"><span class="text-bold">QmClient-windows.zip</span></a>
            <clipboard-copy aria-label="Copy to clipboard digest for QmClient-windows.zip" value="sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"></clipboard-copy>
        </li>
        <li>
            <a href="/o/r/releases/download/v1/QmClient-android.apk"><span class="text-bold">QmClient-android.apk</span></a>
            <clipboard-copy aria-label="Copy to clipboard digest for QmClient-android.apk" value="sha256:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"></clipboard-copy>
        </li>
    "#;
    let map = parse_expanded_assets_digests(html);
    assert_eq!(
        map.get("QmClient-windows.zip").map(String::as_str),
        Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
    );
    assert_eq!(
        map.get("QmClient-android.apk").map(String::as_str),
        Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
    );
}

#[test]
fn parse_expanded_assets_digests_skips_assets_without_digest() {
    let html = r#"
        <li>
            <a href="/o/r/releases/download/v1/no-digest.zip"><span class="text-bold">no-digest.zip</span></a>
        </li>
        <clipboard-copy aria-label="Copy to clipboard digest for with-digest.zip" value="sha256:1111111111111111111111111111111111111111111111111111111111111111"></clipboard-copy>
    "#;
    let map = parse_expanded_assets_digests(html);
    assert!(!map.contains_key("no-digest.zip"));
    assert_eq!(
        map.get("with-digest.zip").map(String::as_str),
        Some("1111111111111111111111111111111111111111111111111111111111111111")
    );
}

#[test]
fn build_update_asset_prefers_expanded_assets_digest() {
    let mut digests = HashMap::new();
    digests.insert(
        "QmClient-windows.zip".to_string(),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
    );
    let result = build_update_asset(
        ReleaseSelection {
            platform: "windows-x86_64".to_string(),
            version: "2.62.4".to_string(),
            asset: GitHubReleaseAsset {
                name: "QmClient-windows.zip".to_string(),
                browser_download_url: "https://github.com/example/release.zip".to_string(),
                size: 42,
                digest: None,
            },
        },
        &digests,
    )
    .expect("应返回更新检查结果")
    .expect("应存在匹配资产");

    match result {
        GitHubReleaseCheck::Download { version, asset } => {
            assert_eq!(version, "2.62.4");
            assert_eq!(
                asset.sha256,
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            );
        }
        GitHubReleaseCheck::Manual { .. } => panic!("expanded digest 存在时应返回下载动作"),
    }
}

#[test]
fn missing_digest_returns_manual_release_action() {
    let result = build_update_asset(
        ReleaseSelection {
            platform: "windows-x86_64".to_string(),
            version: "2.62.4".to_string(),
            asset: GitHubReleaseAsset {
                name: "QmClient-windows.zip".to_string(),
                browser_download_url: "https://github.com/example/release.zip".to_string(),
                size: 42,
                digest: None,
            },
        },
        &HashMap::new(),
    )
    .expect("缺少 digest 应返回手动动作")
    .expect("应存在匹配资产");

    match result {
        GitHubReleaseCheck::Manual { version, message } => {
            assert_eq!(version, "2.62.4");
            assert!(message.contains("sha256"));
        }
        GitHubReleaseCheck::Download { .. } => panic!("缺少 digest 不应返回下载动作"),
    }
}

#[test]
fn select_release_asset_honors_preferred_setup_asset_for_setup_instance() {
    let entry = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    let release = GitHubReleaseResponse {
        tag_name: "v4.1".to_string(),
        html_url: "https://example.test/releases/v4.1".to_string(),
        body: None,
        assets: vec![
            GitHubReleaseAsset {
                name: "QmClient-windows.7z".to_string(),
                browser_download_url: "https://example.test/QmClient-windows.7z".to_string(),
                size: 10,
                digest: Some(
                    "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                        .to_string(),
                ),
            },
            GitHubReleaseAsset {
                name: "QmClient-Setup.exe".to_string(),
                browser_download_url: "https://example.test/QmClient-Setup.exe".to_string(),
                size: 20,
                digest: Some(
                    "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                        .to_string(),
                ),
            },
        ],
        prerelease: false,
        draft: false,
    };
    let digests = HashMap::new();
    let preferred = select_release_asset(ReleaseAssetSelection {
        entry,
        platform: "windows-x86_64",
        release,
        version: "4.1".to_string(),
        digests: &digests,
        preferred_asset: Some("QmClient-Setup.exe"),
    })
    .expect("应返回更新检查结果")
    .expect("应存在匹配资产");
    match preferred {
        GitHubReleaseCheck::Download { asset, .. } => {
            assert!(asset.asset_url.ends_with("QmClient-Setup.exe"));
        }
        GitHubReleaseCheck::Manual { .. } => panic!("Setup 资产应可下载"),
    }
}

#[test]
fn select_release_asset_prefers_expanded_digest_over_missing_api_digest() {
    // 模拟真实场景：标准 release API 不返回 asset.digest，digest 来自 expanded_assets。
    let entry = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    let release = GitHubReleaseResponse {
        tag_name: "v2.62.4".to_string(),
        html_url: "https://github.com/wxj881027/QmClient/releases/tag/v2.62.4".to_string(),
        body: None,
        assets: vec![GitHubReleaseAsset {
            name: "QmClient-windows.zip".to_string(),
            browser_download_url:
                "https://github.com/wxj881027/QmClient/releases/download/v2.62.4/QmClient-windows.zip"
                    .to_string(),
            size: 89531134,
            digest: None,
        }],
        prerelease: false,
        draft: false,
    };
    let mut digests = HashMap::new();
    digests.insert(
        "QmClient-windows.zip".to_string(),
        "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_string(),
    );

    let result = select_release_asset(ReleaseAssetSelection {
        entry,
        platform: "windows-x86_64",
        release,
        version: "2.62.4".to_string(),
        digests: &digests,
        preferred_asset: None,
    })
    .expect("应返回更新检查结果")
    .expect("应存在匹配资产");

    match result {
        GitHubReleaseCheck::Download { version, asset } => {
            assert_eq!(version, "2.62.4");
            assert_eq!(asset.platform, "windows-x86_64");
            assert_eq!(
                asset.sha256,
                "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef"
            );
            assert_eq!(asset.size, 89531134);
        }
        GitHubReleaseCheck::Manual { .. } => {
            panic!("expanded digest 存在时应返回下载动作，而非降级手动")
        }
    }
}

fn preview_release(tag_name: &str, prerelease: bool) -> GitHubReleaseResponse {
    GitHubReleaseResponse {
        tag_name: tag_name.to_string(),
        html_url: format!("https://github.com/example/example/releases/tag/{tag_name}"),
        body: None,
        assets: Vec::new(),
        prerelease,
        draft: false,
    }
}

#[test]
fn select_preview_release_picks_highest_parseable_prerelease_version() {
    let releases = vec![
        preview_release("v4.0-preview.99", true),
        preview_release("v4.1-preview.2", true),
        preview_release("v4.1-preview.10", true),
        // 稳定版不是 preview 候选，即使版本更高。
        preview_release("v5.0", false),
        // 不可解析版本应被跳过。
        preview_release("nightly-2026-06-30", true),
        preview_release("v4.2-preview.0", true),
        preview_release("v4.2.0-preview.1", true),
    ];

    let (release, version) = select_preview_release(releases).expect("应选出最高预览版本");
    assert_eq!(release.tag_name, "v4.1-preview.10");
    assert_eq!(version, "4.1-preview.10");
}

#[test]
fn select_preview_release_prefers_stable_candidate_over_preview_same_core() {
    let releases = vec![
        preview_release("v4.1-preview.99", true),
        // 正式 tag 标记为 prerelease 的人工候选版，同核心版本下高于预览版。
        preview_release("v4.1", true),
    ];

    let (_, version) = select_preview_release(releases).expect("应选出同核心稳定候选");
    assert_eq!(version, "4.1");
}

#[test]
fn select_preview_release_returns_none_without_eligible_release() {
    let mut draft = preview_release("v4.2-preview.9", true);
    draft.draft = true;
    let releases = vec![
        preview_release("v4.1", false),
        preview_release("nightly", true),
        preview_release("v4.1-preview.0", true),
        preview_release("v4.1.0-preview.1", true),
        draft,
    ];

    assert!(select_preview_release(releases).is_none());
}

#[test]
fn asset_patterns_for_platform_cover_qmclient_archives_and_arm64() {
    let qmclient = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    assert_eq!(
        asset_patterns_for_platform(qmclient, "windows-x86_64"),
        &[
            "QmClient-windows.7z",
            "QmClient-windows.zip",
            "QmClient-Setup.exe"
        ]
    );
    assert_eq!(
        asset_patterns_for_platform(qmclient, "windows-arm64"),
        &["QmClient-Setup-arm64.exe"]
    );
    assert_eq!(
        asset_patterns_for_platform(qmclient, "windows-aarch64"),
        &["QmClient-Setup-arm64.exe"]
    );
    assert_eq!(
        asset_patterns_for_platform(qmclient, "linux-x86_64"),
        &["QmClient-ubuntu-24.04.tar.xz", "QmClient-ubuntu.tar.xz"]
    );
    assert_eq!(
        asset_patterns_for_platform(qmclient, "macos"),
        &["QmClient-macOS.dmg"]
    );

    let taterclient = catalog_entry_by_id("taterclient").expect("taterclient catalog entry 应存在");
    assert!(asset_patterns_for_platform(taterclient, "windows-arm64").is_empty());
}

#[test]
fn select_release_asset_respects_catalog_pattern_priority() {
    let entry = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    let release = GitHubReleaseResponse {
        tag_name: "v4.1".to_string(),
        html_url: "https://github.com/example/example/releases/tag/v4.1".to_string(),
        body: None,
        assets: vec![
            GitHubReleaseAsset {
                name: "QmClient-windows.zip".to_string(),
                browser_download_url: "https://example.com/QmClient-windows.zip".to_string(),
                size: 1,
                digest: Some(TEST_DIGEST.to_string()),
            },
            GitHubReleaseAsset {
                name: "QmClient-windows.7z".to_string(),
                browser_download_url: "https://example.com/QmClient-windows.7z".to_string(),
                size: 2,
                digest: Some(TEST_DIGEST.to_string()),
            },
        ],
        prerelease: false,
        draft: false,
    };

    let result = select_release_asset(ReleaseAssetSelection {
        entry,
        platform: "windows-x86_64",
        release,
        version: "4.1".to_string(),
        digests: &HashMap::new(),
        preferred_asset: None,
    })
    .expect("应返回更新检查结果")
    .expect("应存在匹配资产");

    match result {
        GitHubReleaseCheck::Download { asset, .. } => {
            assert!(asset.asset_url.ends_with("QmClient-windows.7z"));
            assert_eq!(asset.size, 2);
        }
        GitHubReleaseCheck::Manual { .. } => panic!("asset 带 digest 时应返回 Download"),
    }
}

#[tokio::test]
async fn check_release_by_channel_rejects_nightly_channel() {
    let entry = catalog_entry_by_id("taterclient").expect("taterclient catalog entry 应存在");
    let error = match check_release_by_channel(entry, "windows-x86_64", "nightly", None).await {
        Ok(_) => panic!("nightly 不应再是有效渠道"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("unsupported channel"));
}

#[tokio::test]
async fn check_release_by_channel_returns_none_for_preview_when_unsupported() {
    let entry = catalog_entry_by_id("taterclient").expect("taterclient catalog entry 应存在");
    let result = check_release_by_channel(entry, "windows-x86_64", "preview", None)
        .await
        .expect("不支持 preview 的客户端应直接返回 None");
    assert!(result.is_none());
}

#[test]
fn github_rate_limit_message_reports_reset_wait() {
    let failure = GitHubHttpFailure {
        status: 403,
        rate_limit_remaining: Some("0"),
        reset_unix: Some(1_000 + 819),
        retry_after_secs: None,
        body: r#"{"message":"API rate limit exceeded"}"#,
    };
    let message = github_http_error_message(failure, 1_000);
    assert!(message.contains("GitHub API 限流（HTTP 403）"));
    assert!(message.contains("未认证配额"));
    assert!(message.contains("约 14 分钟后重置"));
    assert!(message.contains("GITHUB_TOKEN"));
}

#[test]
fn github_rate_limit_message_handles_retry_after_without_reset() {
    let failure = GitHubHttpFailure {
        status: 429,
        rate_limit_remaining: None,
        reset_unix: None,
        retry_after_secs: Some(61),
        body: "",
    };
    let message = github_http_error_message(failure, 1_000);
    assert!(message.contains("GitHub API 限流（HTTP 429）"));
    assert!(message.contains("约 2 分钟后重置"));
}

#[test]
fn github_non_rate_limit_error_keeps_status_and_body_summary() {
    let failure = GitHubHttpFailure {
        status: 404,
        rate_limit_remaining: Some("42"),
        reset_unix: None,
        retry_after_secs: None,
        body: "{\"message\":\"Not Found\"}",
    };
    let message = github_http_error_message(failure, 1_000);
    assert!(message.contains("GitHub API 请求失败（HTTP 404）"));
    assert!(message.contains("Not Found"));
    assert!(!message.contains("GITHUB_TOKEN"));
}
