use super::{
    current_platform_id, fetch_official_releases, parse_content_range_total, releases_from_github,
    select_release_asset, supports_official_version_history, DDNET_CLIENT_ID, PRERELEASE_CHANNEL,
    STABLE_CHANNEL, TEEWORLDS_CLIENT_ID,
};
use crate::github_release::GitHubReleaseResponse;

#[test]
fn official_version_history_only_allows_ddnet_and_teeworlds() {
    assert!(supports_official_version_history("ddnet"));
    assert!(supports_official_version_history("ddnet_vanilla"));
    assert!(supports_official_version_history("teeworlds"));
    assert!(!supports_official_version_history("qmclient"));
    assert!(!supports_official_version_history("taterclient"));
    assert!(!supports_official_version_history("third_party"));
}

#[test]
fn parses_ddnet_releases_grouped_and_filters_non_desktop_assets() {
    let html = r##"
        <h3 id="20.3"><a href="#20.3">DDNet 20.3</a></h3>
        <a href="DDNet-20.3-win64.zip">Windows 64</a>
        <a href="DDNet-20.3-win-arm64.zip">Windows ARM</a>
        <a href="DDNet-20.3-win32.zip">Windows 32</a>
        <a href="DDNet-20.3-linux_x86_64.tar.xz">Linux 64</a>
        <a href="DDNet-20.3-linux_x86.tar.xz">Linux 32</a>
        <a href="DDNet-20.3-macos.dmg">macOS</a>
        <a href="DDNet-20.3.apk">Android</a>
        <a href="DDNet-20.3-emscripten.tar.xz">WASM</a>
        <a href="DDNet-20.3-videorecorder-win64.zip">Video</a>
        <a href="DDNet-20.3.tar.xz">Source</a>
        <h3 id="nightly-builds"><a href="#nightly-builds">Nightly Builds</a></h3>
        <a href="DDNet-nightly-win64.zip">Nightly</a>
        <h3 id="20.2"><a href="#20.2">DDNet 20.2.1</a></h3>
        <a href="DDNet-20.2.1-win64.zip">Windows 64</a>
        <a href="DDNet-20.2.1-osx.dmg">macOS old name</a>
    "##;
    let sha = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  DDNet-20.3-win64.zip
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  DDNet-20.3-linux_x86_64.tar.xz
";

    let releases = crate::ddnet_source::list_official_releases_from_text(html, sha);
    assert_eq!(releases.len(), 2, "应只保留稳定桌面版本");
    assert_eq!(releases[0].client_id, DDNET_CLIENT_ID);
    assert_eq!(releases[0].version, "20.3");
    assert_eq!(releases[0].channel, STABLE_CHANNEL);
    assert_eq!(releases[1].version, "20.2.1");

    let platforms: Vec<&str> = releases[0]
        .assets
        .iter()
        .map(|asset| asset.platform.as_str())
        .collect();
    assert_eq!(
        platforms,
        vec![
            "windows-x86_64",
            "windows-arm64",
            "windows-x86",
            "linux-x86_64",
            "linux-x86",
            "macos",
        ]
    );
    let win64 = releases[0]
        .assets
        .iter()
        .find(|asset| asset.platform == "windows-x86_64")
        .expect("应有 Windows 64 位资产");
    assert_eq!(
        win64.sha256.as_deref(),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(
        win64.asset_url,
        "https://ddnet.org/downloads/DDNet-20.3-win64.zip"
    );
    let linux = releases[0]
        .assets
        .iter()
        .find(|asset| asset.platform == "linux-x86_64")
        .expect("应有 Linux 64 位资产");
    assert_eq!(
        linux.sha256.as_deref(),
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );
    let macos_old = releases[1]
        .assets
        .iter()
        .find(|asset| asset.platform == "macos")
        .expect("旧命名 osx.dmg 也应识别为 macOS");
    assert_eq!(macos_old.file_name, "DDNet-20.2.1-osx.dmg");
    assert!(macos_old.sha256.is_none());
}

#[test]
fn ddnet_release_notes_are_extracted_from_download_sections() {
    let html = r##"
        <h3 id="20.3"><a href="#20.3">DDNet 20.3</a></h3>
        <div class="dlfiles"><a href="DDNet-20.3-win64.zip">Windows</a></div>
        <div class="dlinfo"><strong>Changelog</strong><ul>
          <li>[Client] <strong>Use predicted freezetime</strong> [<strong>Teero</strong>]</li>
          <li>[Server] &amp; fix <code>rcon</code> [<strong>A</strong>]</li>
        </ul></div>
    "##;
    let releases = crate::ddnet_source::list_official_releases_from_text(html, "");
    assert_eq!(releases.len(), 1);
    let notes = releases[0]
        .release_notes
        .as_deref()
        .expect("应解析 DDNet 官方 changelog");
    assert!(notes.contains("[Client] Use predicted freezetime [Teero]"));
    assert!(notes.contains("[Server] & fix rcon [A]"));
    assert!(releases[0].release_notes_zh.is_some());
}

#[test]
fn converts_teeworlds_github_release_list() {
    let json = r#"[
        {
            "tag_name": "0.7.5",
            "html_url": "https://github.com/teeworlds/teeworlds/releases/tag/0.7.5",
            "prerelease": false,
            "body": "For more information visit the [forum](https://www.teeworlds.com/forum/viewtopic.php?id=14785).",
            "assets": [
                {"name": "teeworlds-0.7.5-win64.zip", "browser_download_url": "https://example.test/win64.zip", "size": 10255484, "digest": "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"},
                {"name": "teeworlds-0.7.5-linux_x86_64.tar.gz", "browser_download_url": "https://example.test/linux.tar.gz", "size": 8992685},
                {"name": "teeworlds-0.7.5-osx.dmg", "browser_download_url": "https://example.test/osx.dmg", "size": 10141441},
                {"name": "teeworlds-0.7.5-src.zip", "browser_download_url": "https://example.test/src.zip", "size": 1}
            ]
        },
        {
            "tag_name": "v0.8.0-rc1",
            "html_url": "https://github.com/teeworlds/teeworlds/releases/tag/v0.8.0-rc1",
            "prerelease": true,
            "assets": [
                {"name": "teeworlds-0.8.0-rc1-win32.zip", "browser_download_url": "https://example.test/win32.zip", "size": 0}
            ]
        },
        {
            "tag_name": "0.6.4-release",
            "html_url": "https://github.com/teeworlds/teeworlds/releases/tag/0.6.4-release",
            "assets": [
                {"name": "teeworlds-0.6.4-win64.zip", "browser_download_url": "https://example.test/w.zip", "size": 100}
            ]
        }
    ]"#;
    let releases: Vec<GitHubReleaseResponse> =
        serde_json::from_str(json).expect("示例 GitHub release JSON 应解析成功");
    let output = releases_from_github(
        TEEWORLDS_CLIENT_ID,
        &releases,
        "https://github.com/teeworlds/teeworlds/releases",
    );

    assert_eq!(output.len(), 3);
    assert_eq!(output[0].version, "0.7.5");
    assert_eq!(output[0].channel, STABLE_CHANNEL);
    let platforms: Vec<&str> = output[0]
        .assets
        .iter()
        .map(|asset| asset.platform.as_str())
        .collect();
    assert_eq!(platforms, vec!["windows-x86_64", "linux-x86_64", "macos"]);
    assert_eq!(
        output[0].assets[0].sha256.as_deref(),
        Some("cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc")
    );
    assert_eq!(output[0].assets[0].size, Some(10255484));
    assert!(output[0]
        .release_notes
        .as_deref()
        .is_some_and(|notes| notes.contains("teeworlds.com/forum")));
    assert!(output[0].release_notes_zh.is_some());

    assert_eq!(output[1].version, "0.8.0-rc1");
    assert_eq!(output[1].channel, PRERELEASE_CHANNEL);
    assert!(output[1].prerelease);
    assert_eq!(output[1].assets[0].size, None, "官方未提供大小时应为 None");

    assert_eq!(output[2].version, "0.6.4");
    assert!(output[2].release_notes.is_none());
    assert!(output[2].release_notes_zh.is_none());
}

#[test]
fn select_release_asset_matches_version_and_platform() {
    let releases = vec![super::OfficialRelease {
        client_id: DDNET_CLIENT_ID.to_string(),
        version: "20.3".to_string(),
        channel: STABLE_CHANNEL.to_string(),
        source_url: "https://ddnet.org/downloads/".to_string(),
        prerelease: false,
        release_notes: None,
        release_notes_zh: None,
        assets: vec![super::OfficialReleaseAsset {
            platform: "windows-x86_64".to_string(),
            file_name: "DDNet-20.3-win64.zip".to_string(),
            asset_url: "https://ddnet.org/downloads/DDNet-20.3-win64.zip".to_string(),
            sha256: Some("abc".to_string()),
            size: None,
        }],
    }];

    let (release, asset) = select_release_asset(&releases, "v20.3", "windows-x86_64")
        .expect("应匹配 v 前缀版本与平台资产");
    assert_eq!(release.version, "20.3");
    assert_eq!(asset.file_name, "DDNet-20.3-win64.zip");
    assert!(select_release_asset(&releases, "20.3", "linux-x86_64").is_none());
    assert!(select_release_asset(&releases, "20.2", "windows-x86_64").is_none());
}

#[test]
fn parse_content_range_total_reads_file_size() {
    assert_eq!(
        parse_content_range_total("bytes 0-0/10255484"),
        Some(10_255_484)
    );
    assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
    assert_eq!(parse_content_range_total("bytes 0-0/0"), None);
    assert_eq!(parse_content_range_total("invalid"), None);
}

#[test]
fn current_platform_id_is_desktop_identifier() {
    let platform = current_platform_id();
    assert!(
        platform.starts_with("windows")
            || platform.starts_with("linux")
            || platform == "macos"
            || platform == "unknown"
    );
}

#[tokio::test]
async fn fetch_official_releases_rejects_third_party_clients() {
    let error = fetch_official_releases("qmclient", None)
        .await
        .expect_err("第三方客户端不应支持官方历史版本索引");
    assert!(error.to_string().contains("ddnet / teeworlds"));
}
