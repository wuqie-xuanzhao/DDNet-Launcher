use super::{reviewed_asset_checksum, AssetChecksumQuery};

fn asset_query<'a>(
    version: &'a str,
    platform: &'a str,
    file_name: &'a str,
    expected_size: Option<u64>,
) -> AssetChecksumQuery<'a> {
    AssetChecksumQuery {
        client_id: "teeworlds",
        version,
        platform,
        file_name,
        expected_size,
    }
}

#[test]
fn reviewed_teeworlds_checksum_matches_exact_asset() {
    let entry = reviewed_asset_checksum(asset_query(
        "v0.7.5",
        "windows-x86_64",
        "teeworlds-0.7.5-win64.zip",
        Some(10_255_484),
    ))
    .expect("应命中内置 Teeworlds 校验表");

    assert_eq!(
        entry.sha256,
        "83cd75884a0e8339b4910da1bfe4d737af794d35600cd065e7c2222750b37585"
    );
    assert_eq!(entry.version, "0.7.5");
}

#[test]
fn reviewed_teeworlds_checksum_normalizes_trailing_release() {
    let entry = reviewed_asset_checksum(asset_query(
        "0.6.4-release",
        "windows-x86_64",
        "teeworlds-0.6.4-win64.zip",
        Some(8_127_320),
    ))
    .expect("应支持 0.6.4-release 标记");
    assert_eq!(entry.version, "0.6.4");
}

#[test]
fn reviewed_teeworlds_checksum_rejects_changed_or_unknown_assets() {
    assert!(reviewed_asset_checksum(asset_query(
        "0.7.5",
        "windows-x86_64",
        "teeworlds-0.7.5-win64.zip",
        Some(10_255_485),
    ))
    .is_none());
    assert!(reviewed_asset_checksum(asset_query(
        "0.7.5",
        "linux-x86_64",
        "teeworlds-0.7.5-linux_x86_64.tar.gz",
        None,
    ))
    .is_none());
    assert!(reviewed_asset_checksum(asset_query(
        "0.7.0",
        "windows-x86_64",
        "teeworlds-0.7.0-win64.zip",
        None,
    ))
    .is_none());
    assert!(reviewed_asset_checksum(AssetChecksumQuery {
        client_id: "ddnet",
        version: "20.3",
        platform: "windows-x86_64",
        file_name: "DDNet-20.3-win64.zip",
        expected_size: None,
    })
    .is_none());
}
