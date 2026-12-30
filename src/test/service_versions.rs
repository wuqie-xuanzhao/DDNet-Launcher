use super::{
    filter_releases_for_platform, official_update_check, read_release_cache,
    release_cache_is_fresh, release_cache_path, resolve_asset_sha256, validate_version_component,
    write_release_cache, OfficialReleaseCache, RELEASE_CACHE_TTL_SECS,
};
use crate::models::{UpdateAction, UpdateCheckReason, UpdateSourceKind};
use crate::official_releases::{current_platform_id, OfficialRelease, OfficialReleaseAsset};
use crate::service::Backend;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn version_component_allows_official_release_names() {
    assert!(validate_version_component("20.3").is_ok());
    assert!(validate_version_component("0.6.4-release").is_ok());
    assert!(validate_version_component("0.8.0_rc1").is_ok());
}

#[test]
fn version_component_rejects_path_traversal_and_empty() {
    for invalid in ["", ".", "..", "../evil", "a/b", "a\\b"] {
        assert!(
            validate_version_component(invalid).is_err(),
            "非法版本号 {invalid:?} 应被拒绝"
        );
    }
}

#[test]
fn resolve_asset_sha256_uses_reviewed_teeworlds_table_when_upstream_missing() {
    let release = teeworlds_release("0.7.5");
    let asset = teeworlds_win64_asset("0.7.5", Some(10_255_484), None);

    let hash = resolve_asset_sha256("teeworlds", &release, &asset)
        .expect("Teeworlds 0.7.5 应使用内置审核 SHA-256");
    assert_eq!(
        hash,
        "83cd75884a0e8339b4910da1bfe4d737af794d35600cd065e7c2222750b37585"
    );
}

#[test]
fn resolve_asset_sha256_rejects_unreviewed_or_size_changed_asset() {
    let release = teeworlds_release("0.7.5");
    let changed_size = teeworlds_win64_asset("0.7.5", Some(10_255_485), None);
    assert!(resolve_asset_sha256("teeworlds", &release, &changed_size).is_err());

    let unknown_release = teeworlds_release("9.9.9");
    let unknown_asset = teeworlds_win64_asset("9.9.9", Some(1), None);
    let error = resolve_asset_sha256("teeworlds", &unknown_release, &unknown_asset)
        .expect_err("未审核资产不得自动安装");
    assert!(error.to_string().contains("内置审核校验表"));
}

#[test]
fn resolve_asset_sha256_prefers_upstream_digest() {
    let release = teeworlds_release("0.7.5");
    let asset = teeworlds_win64_asset(
        "0.7.5",
        Some(10_255_484),
        Some("ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789"),
    );

    let hash =
        resolve_asset_sha256("teeworlds", &release, &asset).expect("上游摘要存在时应优先使用");
    assert_eq!(
        hash,
        "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
    );
}

#[test]
fn official_update_check_selects_stable_release_and_tracks_version() {
    let mut old = teeworlds_release("0.7.4");
    old.assets
        .push(teeworlds_win64_asset("0.7.4", Some(10), None));
    let mut new = teeworlds_release("0.7.5");
    new.assets
        .push(teeworlds_win64_asset("0.7.5", Some(20), Some("abcd")));
    let releases = vec![old, new];

    let check = official_update_check("teeworlds", "stable", Some("0.7.4"), &releases);
    assert_eq!(check.latest_version, "0.7.5");
    assert!(check.needs_update);
    assert_eq!(check.action, UpdateAction::Download);
    assert_eq!(check.source_kind, UpdateSourceKind::GithubRelease);
    assert_eq!(check.asset.size, 20);
    assert_eq!(check.asset.sha256, "abcd");

    let up_to_date = official_update_check("teeworlds", "stable", Some("0.7.5"), &releases);
    assert!(!up_to_date.needs_update);
    assert_eq!(up_to_date.action, UpdateAction::None);
    assert!(up_to_date.is_up_to_date());
}

#[test]
fn official_update_check_honors_channel_and_missing_releases() {
    let mut stable = teeworlds_release("0.7.5");
    stable
        .assets
        .push(teeworlds_win64_asset("0.7.5", Some(20), None));
    let mut pre = teeworlds_release("0.7.6-rc1");
    pre.prerelease = true;
    pre.assets
        .push(teeworlds_win64_asset("0.7.6-rc1", Some(21), None));
    let releases = vec![pre.clone(), stable.clone()];

    let stable_check = official_update_check("teeworlds", "stable", Some("0.7.4"), &releases);
    assert_eq!(stable_check.latest_version, "0.7.5");
    // 预览通道仅 QmClient 可用；其他客户端必须返回原因且不回退稳定版。
    let preview_check = official_update_check("teeworlds", "preview", Some("0.7.5"), &releases);
    assert_eq!(preview_check.reason, UpdateCheckReason::NoReleaseForChannel);
    assert_eq!(preview_check.action, UpdateAction::None);
    assert!(!preview_check.needs_update);
    assert!(preview_check
        .message
        .as_deref()
        .is_some_and(|message| message.contains("预览版渠道仅支持 QmClient")));

    let empty = official_update_check("ddnet", "stable", Some("20.3"), &[]);
    assert_eq!(empty.reason, UpdateCheckReason::NoReleaseForChannel);
    assert_eq!(empty.action, UpdateAction::None);
    assert!(!empty.needs_update);
    assert_eq!(empty.source_kind, UpdateSourceKind::DdnetOfficial);
}

#[test]
fn official_update_check_rejects_removed_nightly_channel() {
    let mut pre = teeworlds_release("0.7.6-rc1");
    pre.prerelease = true;
    pre.assets
        .push(teeworlds_win64_asset("0.7.6-rc1", Some(21), None));
    let releases = vec![pre];

    let check = official_update_check("teeworlds", "nightly", Some("0.7.5"), &releases);
    assert_eq!(check.reason, UpdateCheckReason::NoReleaseForChannel);
    assert_eq!(check.action, UpdateAction::None);
    assert!(!check.needs_update);
    assert!(check
        .message
        .as_deref()
        .is_some_and(|message| message.contains("不支持的更新渠道")));
}

fn teeworlds_release(version: &str) -> OfficialRelease {
    OfficialRelease {
        client_id: "teeworlds".to_string(),
        version: version.to_string(),
        channel: "stable".to_string(),
        source_url: "https://github.com/teeworlds/teeworlds/releases".to_string(),
        prerelease: false,
        release_notes: None,
        release_notes_zh: None,
        assets: Vec::new(),
    }
}

fn teeworlds_win64_asset(
    version: &str,
    size: Option<u64>,
    sha256: Option<&str>,
) -> OfficialReleaseAsset {
    OfficialReleaseAsset {
        platform: "windows-x86_64".to_string(),
        file_name: format!("teeworlds-{version}-win64.zip"),
        asset_url: format!(
            "https://github.com/teeworlds/teeworlds/releases/download/{version}/teeworlds-{version}-win64.zip"
        ),
        sha256: sha256.map(str::to_string),
        size,
    }
}

#[test]
fn release_cache_is_fresh_respects_ttl_and_future_timestamps() {
    let now = 100_000;
    assert!(release_cache_is_fresh(now - 1, now));
    assert!(release_cache_is_fresh(now, now));
    assert!(release_cache_is_fresh(
        now - RELEASE_CACHE_TTL_SECS + 1,
        now
    ));
    assert!(!release_cache_is_fresh(now - RELEASE_CACHE_TTL_SECS, now));
    assert!(!release_cache_is_fresh(now + 1, now));
}

#[test]
fn release_cache_roundtrip_and_rejects_empty_cache() {
    let dir = tempfile::tempdir().expect("临时目录");
    let path = release_cache_path(dir.path(), "teeworlds");
    let mut release = teeworlds_release("0.7.5");
    release
        .assets
        .push(teeworlds_win64_asset("0.7.5", Some(10_255_484), None));
    let cache = OfficialReleaseCache {
        fetched_at: 42,
        releases: vec![release],
    };

    write_release_cache(&path, &cache).expect("缓存应写入");
    let loaded = read_release_cache(&path).expect("缓存应可读取");
    assert_eq!(loaded.fetched_at, 42);
    assert_eq!(loaded.releases.len(), 1);
    assert_eq!(loaded.releases[0].version, "0.7.5");

    write_release_cache(
        &path,
        &OfficialReleaseCache {
            fetched_at: 42,
            releases: Vec::new(),
        },
    )
    .expect("空缓存应写入");
    assert!(read_release_cache(&path).is_none());
}

#[test]
fn filter_releases_for_platform_keeps_only_versions_with_current_asset() {
    let mut current = teeworlds_release("0.7.5");
    current.assets.push(OfficialReleaseAsset {
        platform: current_platform_id().to_string(),
        file_name: "teeworlds.zip".to_string(),
        asset_url: "https://example.com/teeworlds.zip".to_string(),
        sha256: None,
        size: Some(1),
    });
    let mut other = teeworlds_release("0.7.4");
    other.assets.push(OfficialReleaseAsset {
        platform: "unknown-platform".to_string(),
        file_name: "teeworlds-other.zip".to_string(),
        asset_url: "https://example.com/teeworlds-other.zip".to_string(),
        sha256: None,
        size: Some(1),
    });

    let filtered = filter_releases_for_platform(vec![current, other]);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].version, "0.7.5");
}

#[tokio::test]
async fn list_official_releases_uses_fresh_cache_without_network() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let mut release = teeworlds_release("0.7.5");
    release.assets.push(OfficialReleaseAsset {
        platform: current_platform_id().to_string(),
        file_name: "teeworlds.zip".to_string(),
        asset_url: "https://example.com/teeworlds.zip".to_string(),
        sha256: None,
        size: Some(1),
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("系统时间应有效")
        .as_secs();
    let cache = OfficialReleaseCache {
        fetched_at: now,
        releases: vec![release],
    };
    write_release_cache(&release_cache_path(dir.path(), "teeworlds"), &cache).expect("缓存应写入");

    let releases = backend
        .list_official_releases("teeworlds")
        .await
        .expect("有效缓存不应触发网络请求");
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].version, "0.7.5");
}

#[tokio::test]
async fn install_official_release_rejects_third_party_before_network() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let error = backend
        .install_official_release("qmclient", "1.0.0")
        .await
        .expect_err("第三方客户端不应走官方历史版本安装");

    assert!(error.to_string().contains("官方历史版本仅支持"));
}

#[tokio::test]
async fn install_official_release_rejects_invalid_version_before_network() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let error = backend
        .install_official_release("ddnet", "../20.3")
        .await
        .expect_err("路径穿越版本号应被拒绝");

    assert!(error.to_string().contains("非法版本号"));
}

#[tokio::test]
async fn list_official_releases_rejects_third_party_before_network() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let error = backend
        .list_official_releases("taterclient")
        .await
        .expect_err("第三方客户端不应查询官方历史版本");

    assert!(error.to_string().contains("官方历史版本仅支持"));
}

#[tokio::test]
async fn install_official_release_rejects_concurrent_install_before_network() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    backend
        .official_install_busy
        .store(true, std::sync::atomic::Ordering::Release);

    let error = backend
        .install_official_release("ddnet", "20.3")
        .await
        .expect_err("已有安装任务时应拒绝并发安装");

    assert!(error
        .to_string()
        .contains("已有官方版本下载或安装任务进行中"));
}
