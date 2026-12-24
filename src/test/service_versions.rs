use super::{resolve_asset_sha256, validate_version_component};
use crate::official_releases::{OfficialRelease, OfficialReleaseAsset};
use crate::service::Backend;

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
