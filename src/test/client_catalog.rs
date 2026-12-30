use super::{
    catalog_entries, catalog_entry_by_id, ddnet_steam_url, match_catalog_by_directory_markers,
    match_catalog_by_hash, match_catalog_by_pe, match_catalog_entry, normalize_client_id,
    third_party_entry, PeMatchStrength,
};

#[test]
fn normalize_client_id_migrates_legacy_ids() {
    assert_eq!(normalize_client_id("ddnet_vanilla"), "ddnet");
    assert_eq!(normalize_client_id("ddnet"), "ddnet");
    assert_eq!(normalize_client_id("qmclient"), "qmclient");
    assert_eq!(normalize_client_id("taterclient"), "taterclient");
    assert_eq!(normalize_client_id("bestclient"), "third_party");
    assert_eq!(normalize_client_id("cactusclient"), "third_party");
    assert_eq!(normalize_client_id("third_party"), "third_party");
}

#[test]
fn catalog_entry_by_id_finds_known_clients_and_migrates_legacy() {
    assert_eq!(
        catalog_entry_by_id("qmclient").map(|entry| entry.client_id),
        Some("qmclient")
    );
    assert_eq!(
        catalog_entry_by_id("ddnet").map(|entry| entry.client_id),
        Some("ddnet")
    );
    // 旧 ID 经 normalize 后应命中 ddnet entry
    assert_eq!(
        catalog_entry_by_id("ddnet_vanilla").map(|entry| entry.client_id),
        Some("ddnet")
    );
    assert!(catalog_entry_by_id("unknown-client").is_none());
}

#[test]
fn match_catalog_entry_matches_by_alias_in_path() {
    let qmclient = match_catalog_entry("D:/Games/QmClient").expect("应匹配 QmClient");
    assert_eq!(qmclient.client_id, "qmclient");

    let taterclient = match_catalog_entry("/home/user/tclient-build").expect("应匹配 TaterClient");
    assert_eq!(taterclient.client_id, "taterclient");

    let ddnet = match_catalog_entry("C:/Steam/steamapps/common/ddnet").expect("应匹配 DDNet");
    assert_eq!(ddnet.client_id, "ddnet");

    let teeworlds = match_catalog_entry("D:/Games/Teeworlds").expect("应匹配 Teeworlds");
    assert_eq!(teeworlds.client_id, "teeworlds");
}

#[test]
fn match_catalog_entry_treats_unmaintained_forks_as_generic() {
    assert!(match_catalog_entry("D:/Games/BestClient").is_none());
    assert!(match_catalog_entry("D:/Games/Cactus").is_none());
}

#[test]
fn match_catalog_entry_returns_none_when_no_alias_matches() {
    assert!(match_catalog_entry("D:/Games/random-shooter").is_none());
}

#[test]
fn catalog_entries_contains_core_clients_and_excludes_third_party() {
    // third_party 是 fallback slot，由 third_party_entry() 单独返回，不在 CATALOG
    // 里（不进 gallery 显示），见 client_catalog.rs:third_party_entry 的注释。
    let ids: Vec<&str> = catalog_entries()
        .iter()
        .map(|entry| entry.client_id)
        .collect();
    assert!(ids.contains(&"qmclient"));
    assert!(ids.contains(&"taterclient"));
    assert!(ids.contains(&"ddnet"));
    assert!(ids.contains(&"teeworlds"));
    assert!(!ids.contains(&"bestclient"));
    assert!(!ids.contains(&"cactusclient"));
    assert!(
        !ids.contains(&"third_party"),
        "third_party 不应出现在 catalog_entries（仅作为 fallback slot）"
    );
}

#[test]
fn third_party_entry_is_fallback_slot() {
    assert_eq!(third_party_entry().client_id, "third_party");
}

#[test]
fn qmclient_catalog_declares_preview_channel_and_platform_assets() {
    use crate::client_catalog::UpdateSourceDescriptor;

    let qmclient = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    let UpdateSourceDescriptor::GithubRelease {
        windows_assets,
        windows_arm64_assets,
        macos_assets,
        linux_assets,
        supports_preview,
        ..
    } = qmclient.update_source
    else {
        panic!("qmclient 应使用 GitHub Release 更新源");
    };
    assert!(supports_preview);
    assert_eq!(
        windows_assets,
        &[
            "QmClient-windows.7z",
            "QmClient-windows.zip",
            "QmClient-Setup.exe"
        ]
    );
    assert_eq!(windows_arm64_assets, &["QmClient-Setup-arm64.exe"]);
    assert_eq!(macos_assets, &["QmClient-macOS.dmg"]);
    assert_eq!(
        linux_assets,
        &["QmClient-ubuntu-24.04.tar.xz", "QmClient-ubuntu.tar.xz"]
    );

    let taterclient = catalog_entry_by_id("taterclient").expect("taterclient catalog entry 应存在");
    let UpdateSourceDescriptor::GithubRelease {
        windows_arm64_assets,
        supports_preview,
        ..
    } = taterclient.update_source
    else {
        panic!("taterclient 应使用 GitHub Release 更新源");
    };
    assert!(!supports_preview);
    assert!(windows_arm64_assets.is_empty());
}

#[test]
fn ddnet_steam_url_points_to_steam_store_app() {
    assert!(ddnet_steam_url().contains("412220"));
}

// ===== PE 元信息匹配 =====

#[test]
fn match_catalog_by_pe_returns_none_when_ddnet_family_shares_pe() {
    // 真实场景：DDNet / TaterClient 的 PE
    // 都继承上游硬编码值 "DDNet Team" / "DDNet"，多个 entry 同时匹配，
    // PE 元信息无法区分 → 必须返回 None，让识别走路径 + sha256。
    assert!(
        match_catalog_by_pe(Some("DDNet Team"), Some("DDNet")).is_none(),
        "多个 entry 都匹配时应返回 None，避免把衍生客户端误识别为 ddnet"
    );
}

#[test]
fn match_catalog_by_pe_identifies_qmclient_strong() {
    for product in ["QmClient", "QmClient Nightly"] {
        let (entry, strength) = match_catalog_by_pe(Some("QmClient"), Some(product))
            .expect("QmClient PE 应唯一匹配 catalog");
        assert_eq!(entry.client_id, "qmclient");
        assert_eq!(strength, PeMatchStrength::Strong);
    }
}

#[test]
fn match_catalog_by_pe_marks_single_field_qmclient_as_weak() {
    let (entry, strength) =
        match_catalog_by_pe(Some("QmClient"), None).expect("CompanyName 应唯一匹配 qmclient");
    assert_eq!(entry.client_id, "qmclient");
    assert_eq!(strength, PeMatchStrength::Weak);

    let (entry, strength) =
        match_catalog_by_pe(None, Some("QmClient")).expect("ProductName 应唯一匹配 qmclient");
    assert_eq!(entry.client_id, "qmclient");
    assert_eq!(strength, PeMatchStrength::Weak);
}

#[test]
fn match_catalog_by_pe_returns_none_for_cross_field_ambiguity() {
    assert!(match_catalog_by_pe(Some("QmClient"), Some("DDNet")).is_none());
    assert!(match_catalog_by_pe(Some("DDNet Team"), Some("QmClient")).is_none());
}

#[test]
fn match_catalog_by_pe_is_case_insensitive() {
    let (entry, strength) = match_catalog_by_pe(Some("qmclient"), Some("QMCLIENT NIGHTLY"))
        .expect("大小写不敏感匹配应命中 qmclient");
    assert_eq!(entry.client_id, "qmclient");
    assert_eq!(strength, PeMatchStrength::Strong);
}

#[test]
fn match_catalog_by_pe_returns_none_when_no_field_matches() {
    assert!(match_catalog_by_pe(Some("Unknown Studio"), Some("Unknown Game")).is_none());
}

#[test]
fn match_catalog_by_pe_returns_none_when_both_none() {
    // 非 PE 文件 / PE 无 VS_VERSION_INFO → 字段都 None → None
    assert!(match_catalog_by_pe(None, None).is_none());
}

#[test]
fn catalog_pe_fields_use_real_ddnet_upstream_values() {
    // 数据完整性回归：继续继承上游 PE 的客户端必须使用真实值 "DDNet Team"/"DDNet"，
    // 而不是按 repo owner 推断的占位值（历史 bug 来源）。
    let ddnet_family: &[&str] = &["ddnet", "taterclient"];
    for client_id in ddnet_family {
        let entry = catalog_entry_by_id(client_id).expect("catalog entry 应存在");
        assert!(
            entry
                .pe_company_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case("DDNet Team")),
            "{client_id} 的 pe_company_names 必须包含真实值 'DDNet Team'"
        );
        assert!(
            entry
                .pe_product_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case("DDNet")),
            "{client_id} 的 pe_product_names 必须包含真实值 'DDNet'"
        );
    }

    // QmClient 已改用独立 PE 元信息，不再继承上游字段，避免与 DDNet 家族混淆。
    let qmclient = catalog_entry_by_id("qmclient").expect("qmclient catalog entry 应存在");
    assert_eq!(qmclient.pe_company_names, &["QmClient"]);
    assert_eq!(qmclient.pe_product_names, &["QmClient", "QmClient Nightly"]);
}

#[test]
fn match_catalog_by_directory_markers_recognizes_qmclient_install() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let qmclient_dir = temp_dir.path().join("RenamedInstall");
    std::fs::create_dir(&qmclient_dir).expect("测试目录应创建成功");
    std::fs::write(
        qmclient_dir.join("QmClient-Setup.ini"),
        b"[Setup]\nVersion=4.0\n",
    )
    .expect("安装标记文件应写入成功");
    std::fs::write(qmclient_dir.join("QmClient-Updater.exe"), b"").expect("更新器应写入成功");

    let entry = match_catalog_by_directory_markers(&qmclient_dir).expect("应通过特征文件识别");
    assert_eq!(entry.client_id, "qmclient");

    let single_marker_dir = temp_dir.path().join("SingleMarker");
    std::fs::create_dir(&single_marker_dir).expect("测试目录应创建成功");
    std::fs::write(single_marker_dir.join("QmClient-Updater.exe"), b"")
        .expect("单个标记文件应写入成功");
    assert!(match_catalog_by_directory_markers(&single_marker_dir).is_none());

    let other_client_dir = temp_dir.path().join("TClient");
    std::fs::create_dir(&other_client_dir).expect("测试目录应创建成功");
    std::fs::write(other_client_dir.join("QmClient-Setup.ini"), b"").expect("残留标记应写入成功");
    std::fs::write(other_client_dir.join("QmClient-Updater.exe"), b"")
        .expect("残留更新器应写入成功");
    assert!(match_catalog_by_directory_markers(&other_client_dir).is_none());

    let empty_dir = temp_dir.path().join("Other");
    std::fs::create_dir(&empty_dir).expect("测试目录应创建成功");
    assert!(match_catalog_by_directory_markers(&empty_dir).is_none());
}

#[test]
fn match_catalog_by_hash_returns_none_for_unknown_hash() {
    // catalog known_hashes 初始为空（等用户填实际 release sha256），任何 hash 都返回 None。
    // 真实命中场景由 registry 指纹库（用户下载记录）覆盖。
    assert!(match_catalog_by_hash("deadbeef").is_none());
}

#[test]
fn match_catalog_by_hash_is_case_insensitive() {
    // 防御：未来填充 known_hashes 时大小写比较应统一
    assert!(match_catalog_by_hash("ABCDEF").is_none());
    assert!(match_catalog_by_hash("abcdef").is_none());
}
