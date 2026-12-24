use crate::client_scan as scan;
use crate::models::ClientInstallSource;

#[test]
fn validate_client_dir_returns_ok_for_complete_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.health, crate::models::ClientHealth::Ok);
    assert!(installation.executable_path.ends_with("DDNet.exe"));
}

#[test]
fn validate_client_dir_classifies_teeworlds_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("Teeworlds");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("teeworlds.exe"), b"MZ").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "teeworlds");
    assert_eq!(installation.display_name, "Teeworlds");
    assert_eq!(installation.health, crate::models::ClientHealth::Ok);
    assert!(installation.executable_path.ends_with("teeworlds.exe"));
}

#[test]
fn user_data_dir_prefers_teeworlds_folder_for_teeworlds_only() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let root = temp_dir.path();
    std::fs::create_dir(root.join("Teeworlds")).expect("Teeworlds 目录应创建成功");
    std::fs::create_dir(root.join("DDNet")).expect("DDNet 目录应创建成功");

    let teeworlds = scan::find_client_user_data_dir_in(root, "teeworlds")
        .expect("Teeworlds 应使用 Teeworlds 用户目录");
    assert!(teeworlds.ends_with("Teeworlds"));
    let ddnet =
        scan::find_client_user_data_dir_in(root, "ddnet").expect("DDNet 应优先使用 DDNet 用户目录");
    assert!(ddnet.ends_with("DDNet"));
}

#[test]
fn user_data_dir_matches_ddnet_teeworlds_fallback_rules() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let root = temp_dir.path();

    // 光有 Teeworlds 时：Teeworlds 使用它；DDNet 按官方规则回退到 Teeworlds。
    std::fs::create_dir(root.join("Teeworlds")).expect("Teeworlds 目录应创建成功");
    assert!(scan::find_client_user_data_dir_in(root, "ddnet")
        .expect("DDNet 在自身目录不存在时应回退到 Teeworlds")
        .ends_with("Teeworlds"));
    assert!(scan::find_client_user_data_dir_in(root, "teeworlds")
        .expect("Teeworlds 应使用 Teeworlds 目录")
        .ends_with("Teeworlds"));

    // 只有 DDNet 时：Teeworlds 不得误用 DDNet 目录。
    std::fs::remove_dir(root.join("Teeworlds")).expect("清理 Teeworlds 目录");
    std::fs::create_dir(root.join("DDNet")).expect("DDNet 目录应创建成功");
    assert!(
        scan::find_client_user_data_dir_in(root, "teeworlds").is_none(),
        "Teeworlds 不应回退使用 DDNet 目录"
    );
    assert!(scan::find_client_user_data_dir_in(root, "ddnet")
        .expect("DDNet 应使用 DDNet 目录")
        .ends_with("DDNet"));
}

#[test]
fn validate_client_dir_classifies_unknown_complete_directory_as_third_party() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("CustomClient");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "third_party");
    assert_eq!(installation.display_name, "CustomClient");
    assert_eq!(installation.health, crate::models::ClientHealth::Ok);
    assert!(installation.last_scanned_at.is_some());
}

#[test]
fn validate_client_dir_classifies_qmclient_directory_by_name() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("QmClient");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "qmclient");
    assert_eq!(installation.display_name, "QmClient");
    assert_eq!(
        installation.confidence,
        crate::models::ClientConfidence::Compatible
    );
}

#[test]
fn validate_client_dir_classifies_qmclient_by_install_markers_after_rename() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("MyGameClient");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");
    std::fs::write(
        install_dir.join("QmClient-Setup.ini"),
        b"[Setup]\nVersion=4.0\n",
    )
    .expect("QmClient 安装标记应写入成功");
    std::fs::write(install_dir.join("QmClient-Updater.exe"), b"").expect("更新器应写入成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "qmclient");
    assert_eq!(installation.display_name, "QmClient");
    assert_eq!(
        installation.confidence,
        crate::models::ClientConfidence::Verified
    );
}

#[test]
fn validate_client_dir_uses_ddnet_client_id_for_official_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("DDNet");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"MZ").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "ddnet");
    assert_ne!(installation.client_id, "ddnet_vanilla");
    assert_eq!(installation.display_name, "DDNet");
}

#[test]
fn validate_client_dir_detects_steam_ddnet_source() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir
        .path()
        .join("SteamLibrary")
        .join("steamapps")
        .join("common")
        .join("DDNet");
    std::fs::create_dir_all(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"MZ").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "ddnet");
    assert_eq!(installation.install_source, ClientInstallSource::Steam);
    assert_eq!(
        installation.upstream_url.as_deref(),
        Some("https://store.steampowered.com/app/412220/DDNet/")
    );
}

#[test]
fn validate_client_dir_detects_third_party_replaced_inside_steam_dir() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir
        .path()
        .join("SteamLibrary")
        .join("steamapps")
        .join("common")
        .join("ddnet");
    std::fs::create_dir_all(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet.exe"), b"MZ").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");
    std::fs::write(install_dir.join("QmClient-Setup.ini"), b"[Setup]\n")
        .expect("测试 QmClient 标记应写入成功");
    std::fs::write(install_dir.join("QmClient-Updater.exe"), b"")
        .expect("测试 QmClient 更新器标记应写入成功");

    let installation = scan::validate_client_dir(&install_dir).expect("完整目录应验证成功");

    assert_eq!(installation.client_id, "qmclient");
    assert_eq!(installation.display_name, "QmClient");
    assert_eq!(installation.install_source, ClientInstallSource::Steam);
}

#[test]
fn validate_client_dir_accepts_macos_app_bundle() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let app_dir = temp_dir.path().join("QmClient.app");
    std::fs::create_dir_all(app_dir.join("Contents").join("MacOS"))
        .expect("测试 MacOS 目录应创建成功");
    std::fs::create_dir_all(app_dir.join("Contents").join("Resources").join("data"))
        .expect("测试 data 目录应创建成功");
    std::fs::write(
        app_dir.join("Contents").join("MacOS").join("DDNet"),
        b"mach-o",
    )
    .expect("测试 bundle 可执行文件应写入成功");
    std::fs::write(app_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");

    let installation = scan::validate_client_dir(&app_dir).expect(".app bundle 应验证成功");

    assert_eq!(installation.client_id, "qmclient");
    assert!(installation
        .executable_path
        .ends_with("QmClient.app/Contents/MacOS/DDNet"));
    assert!(installation
        .data_dir
        .ends_with("QmClient.app/Contents/Resources/data"));
}

#[test]
fn validate_client_dir_accepts_linux_ddnet_executable_name() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("TClient-linux");
    std::fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    std::fs::write(install_dir.join("DDNet"), b"elf").expect("测试 Linux 可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(&install_dir).expect("Linux 目录应验证成功");

    assert_eq!(installation.client_id, "taterclient");
    assert!(installation
        .executable_path
        .ends_with("TClient-linux/DDNet"));
}

#[test]
fn validate_client_dir_reports_missing_executable() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation =
        scan::validate_client_dir(install_dir).expect("缺少可执行文件也应返回安装记录");

    assert_eq!(
        installation.health,
        crate::models::ClientHealth::MissingExecutable
    );
}

#[test]
fn validate_client_dir_reports_missing_storage_cfg() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation =
        scan::validate_client_dir(install_dir).expect("缺少 storage.cfg 也应返回安装记录");

    assert_eq!(
        installation.health,
        crate::models::ClientHealth::MissingStorageCfg
    );
}

#[test]
fn validate_client_dir_reports_missing_data_dir() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");

    let installation = scan::validate_client_dir(install_dir).expect("缺少 data 也应返回安装记录");

    assert_eq!(
        installation.health,
        crate::models::ClientHealth::MissingDataDir
    );
}

#[test]
fn validate_client_dir_rejects_non_directory_input() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let file_path = temp_dir.path().join("DDNet.exe");
    std::fs::write(&file_path, b"").expect("测试文件应写入成功");

    let result = scan::validate_client_dir(&file_path);

    assert!(result.is_err());
}

#[test]
fn validate_client_dir_uses_canonical_path_for_stable_id() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let direct = scan::validate_client_dir(install_dir).expect("直接路径应验证成功");
    let dotted = scan::validate_client_dir(&install_dir.join(".")).expect("等价路径应验证成功");

    assert_eq!(direct.id, dotted.id);
}

#[test]
fn normalize_path_replaces_backslashes_with_forward_slashes() {
    assert_eq!(
        scan::normalize_path(std::path::Path::new(r"C:\Games\QmClient\DDNet.exe")),
        "C:/Games/QmClient/DDNet.exe"
    );
}

#[test]
fn normalize_for_compare_trims_trailing_slash_and_lowercases_on_windows() {
    // Windows：大小写不敏感 + 去尾斜杠
    let expected = if cfg!(windows) {
        "c:/games/qmclient"
    } else {
        "C:/Games/QmClient"
    };
    assert_eq!(
        scan::normalize_for_compare(std::path::Path::new(r"C:\Games\QmClient\")),
        expected
    );
    assert_eq!(
        scan::normalize_for_compare(std::path::Path::new("C:/Games/QmClient/")),
        expected
    );
}

#[test]
fn stable_installation_id_uses_fixed_fnv1a64_value() {
    assert_eq!(
        scan::stable_installation_id("qmclient", "C:/Games/QmClient"),
        "qmclient-0010748f07d5a3e0"
    );
}

#[test]
fn infer_client_identity_matches_qmclient_path() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/QmClient"),
        None,
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.display_name, "QmClient");
    assert_eq!(identity.install_source, ClientInstallSource::Manual);
    assert!(identity.upstream_url.is_some());
}

#[test]
fn infer_client_identity_prefers_qmclient_under_ddnet_parent() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("E:/Games/DDnet/客户端/QmClient"),
        None,
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.display_name, "QmClient");
}

#[test]
fn infer_client_identity_identifies_qmclient_by_pe_metadata() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/RandomClient"),
        Some("QmClient"),
        Some("QmClient"),
        None,
        Some("4.0"),
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.display_name, "QmClient");
    assert_eq!(identity.version.as_deref(), Some("4.0"));
    assert_eq!(
        scan::confidence_for_identity(&identity, &crate::models::ClientHealth::Ok),
        crate::models::ClientConfidence::Verified
    );

    let nightly = scan::infer_client_identity(
        std::path::Path::new("D:/Games/NightlyStaging"),
        Some("QmClient"),
        Some("QmClient Nightly"),
        None,
        Some("4.0-preview.204"),
    );
    assert_eq!(nightly.client_id, "qmclient");
    assert_eq!(nightly.version.as_deref(), Some("4.0-preview.204"));
    assert_eq!(
        scan::confidence_for_identity(&nightly, &crate::models::ClientHealth::Ok),
        crate::models::ClientConfidence::Verified
    );
}

#[test]
fn infer_client_identity_keeps_legacy_qmclient_path_fallback() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/QmClient"),
        Some("DDNet Team"),
        Some("DDNet"),
        None,
        Some("4.0"),
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.version.as_deref(), Some("4.0"));
    assert_eq!(
        scan::confidence_for_identity(&identity, &crate::models::ClientHealth::Ok),
        crate::models::ClientConfidence::Compatible
    );
}

#[test]
fn infer_client_identity_marks_single_pe_field_as_compatible() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/RandomClient"),
        Some("QmClient"),
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(
        scan::confidence_for_identity(&identity, &crate::models::ClientHealth::Ok),
        crate::models::ClientConfidence::Compatible
    );
}

#[test]
fn infer_client_identity_uses_pe_file_version_fallback() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/QmClient"),
        None,
        None,
        None,
        Some("18.9.1"),
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.version.as_deref(), Some("18.9.1"));
}

#[test]
fn infer_client_identity_marks_steam_ddnet_as_steam_source() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        None,
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "ddnet");
    assert_eq!(identity.display_name, "DDNet");
    assert_eq!(identity.install_source, ClientInstallSource::Steam);
}

#[test]
fn infer_client_identity_falls_back_to_third_party_for_unknown_path() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/random-game"),
        None,
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "third_party");
    assert_eq!(identity.display_name, "random-game");
    assert_eq!(identity.install_source, ClientInstallSource::Manual);
    assert!(identity.upstream_url.is_none());
}

// ===== PE 元信息优先级测试 =====

#[test]
fn infer_client_identity_falls_back_to_path_when_pe_indistinguishable() {
    // 真实场景：PE 元信息是 "DDNet Team"/"DDNet"（DDNet / TaterClient 都匹配，
    // match_catalog_by_pe 返回 None），路径含 "tclient" → 命中 TaterClient。
    // 历史反例：旧逻辑会把任何 PE="DDNet Team" 的客户端识别为 ddnet 原版。
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/tclient-fork"),
        Some("DDNet Team"),
        Some("DDNet"),
        None,
        None,
    );
    assert_eq!(
        identity.client_id, "taterclient",
        "PE 不可区分时应 fallback 到路径匹配"
    );
}

#[test]
fn infer_client_identity_treats_unmaintained_forks_as_third_party() {
    // 仅维护 QmClient / TaterClient；其它衍生客户端统一归入 third_party。
    for path in [
        "D:/Games/BestClient",
        "D:/Games/Cactus",
        "D:/Games/cactusclient",
    ] {
        let identity = scan::infer_client_identity(
            std::path::Path::new(path),
            Some("DDNet Team"),
            Some("DDNet"),
            None,
            None,
        );
        assert_eq!(
            identity.client_id, "third_party",
            "路径 {path} 应为通用第三方"
        );
    }
}

#[test]
fn infer_client_identity_returns_third_party_when_pe_indistinguishable_and_path_misses() {
    // 路径无任何 alias 命中，PE 元信息 DDNet 家族 entry 都匹配（"DDNet Team"/"DDNet"）
    // → match_catalog_by_pe 返回 None → 路径无命中 → third_party fallback。
    // 历史反例：旧逻辑会把这种场景识别为 ddnet，错误归属。
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/MyStuff/random-folder"),
        Some("DDNet Team"),
        Some("DDNet"),
        None,
        None,
    );
    assert_eq!(identity.client_id, "third_party");
}

#[test]
fn infer_client_identity_falls_back_to_path_when_pe_does_not_match() {
    // PE 元信息不匹配任何 catalog entry（第三方发行方），应 fallback 到路径匹配
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/QmClient"),
        Some("Unknown Studio"),
        Some("Custom Fork"),
        None,
        None,
    );
    assert_eq!(
        identity.client_id, "qmclient",
        "PE 不匹配时应 fallback 到路径匹配"
    );
}

#[test]
fn infer_client_identity_falls_back_to_third_party_when_both_pe_and_path_miss() {
    let identity = scan::infer_client_identity(
        std::path::Path::new("D:/Games/random-shooter"),
        Some("Unknown Studio"),
        Some("Some Game"),
        None,
        None,
    );
    assert_eq!(identity.client_id, "third_party");
}

#[test]
fn infer_client_identity_steam_path_detects_replaced_third_party_pe() {
    // Steam DDNet 目录中若被替换成未知第三方客户端，PE 元信息应覆盖路径默认值。
    let identity = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        Some("Custom Studio"),
        Some("Custom Fork"),
        None,
        None,
    );
    assert_eq!(identity.client_id, "third_party");
    assert_eq!(identity.install_source, ClientInstallSource::Steam);

    // 自定义发行方但继承 ProductName "DDNet" 也应按第三方处理。
    let inherited_product = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        Some("Custom Studio"),
        Some("DDNet"),
        None,
        None,
    );
    assert_eq!(inherited_product.client_id, "third_party");
    assert_eq!(inherited_product.install_source, ClientInstallSource::Steam);
}

#[test]
fn infer_client_identity_steam_path_prefers_known_third_party_pe() {
    // Steam 目录中被 QmClient 替换时，应识别为 qmclient 且保留 Steam 来源。
    let identity = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        Some("QmClient"),
        Some("QmClient"),
        None,
        Some("18.9.1"),
    );
    assert_eq!(identity.client_id, "qmclient");
    assert_eq!(identity.display_name, "QmClient");
    assert_eq!(identity.install_source, ClientInstallSource::Steam);
    assert_eq!(identity.version.as_deref(), Some("18.9.1"));
}

#[test]
fn infer_client_identity_steam_path_defaults_to_official_ddnet_without_pe() {
    // 没有相反证据时，Steam 目录仍按官方 DDNet 处理。
    let identity = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        None,
        None,
        None,
        None,
    );
    assert_eq!(identity.client_id, "ddnet");
    assert_eq!(identity.install_source, ClientInstallSource::Steam);
}

#[test]
fn infer_client_identity_steam_path_keeps_ddnet_family_pe_as_official() {
    // 第三方衍生客户端常继承 DDNet 家族 PE，无法区分时维持 Steam 官方默认。
    let identity = scan::infer_client_identity(
        std::path::Path::new("C:/Steam/steamapps/common/ddnet"),
        Some("DDNet Team"),
        Some("DDNet"),
        None,
        None,
    );
    assert_eq!(identity.client_id, "ddnet");
    assert_eq!(identity.install_source, ClientInstallSource::Steam);
}

// ===== 兼容性检测测试 =====

/// 构造一个最小有效 PE 文件，仅包含 DOS header + PE signature + COFF Machine 字段。
fn make_test_pe(machine: u16) -> Vec<u8> {
    let mut data = vec![0u8; 128];

    // DOS header magic
    data[0] = b'M';
    data[1] = b'Z';

    // PE offset at 0x3C
    let pe_offset = 0x40u32;
    data[0x3C..0x40].copy_from_slice(&pe_offset.to_le_bytes());

    // PE signature
    data[0x40] = b'P';
    data[0x41] = b'E';
    data[0x42] = 0;
    data[0x43] = 0;

    // COFF header machine field
    data[0x44..0x46].copy_from_slice(&machine.to_le_bytes());

    data
}

#[test]
fn pe_architecture_parses_x86_pe() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_x86.exe");
    std::fs::write(&path, make_test_pe(0x014c)).expect("测试 PE 应写入成功");
    assert_eq!(scan::pe_architecture(&path), Some("x86"));
}

#[test]
fn pe_architecture_parses_x64_pe() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_x64.exe");
    std::fs::write(&path, make_test_pe(0x8664)).expect("测试 PE 应写入成功");
    assert_eq!(scan::pe_architecture(&path), Some("x86_64"));
}

#[test]
fn pe_architecture_returns_none_for_non_pe() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("not_pe.txt");
    std::fs::write(&path, b"hello world").expect("测试文件应写入成功");
    assert_eq!(scan::pe_architecture(&path), None);
}

#[test]
fn pe_architecture_returns_none_for_mz_without_valid_pe() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("broken.exe");
    let mut data = vec![0u8; 128];
    data[0] = b'M';
    data[1] = b'Z';
    // 不写入有效的 PE offset，导致解析失败
    std::fs::write(&path, data).expect("测试文件应写入成功");
    assert_eq!(scan::pe_architecture(&path), None);
}

#[test]
fn detect_client_compatibility_returns_supported_for_valid_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    std::fs::write(install_dir.join("DDNet.exe"), make_test_pe(0x8664))
        .expect("测试可执行文件应写入成功");
    std::fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    std::fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let installation = scan::validate_client_dir(install_dir).expect("完整目录应验证成功");

    assert_eq!(
        installation.compatibility.status,
        crate::models::CompatibilityStatus::Supported
    );
    assert!(installation.compatibility.can_launch);
    assert!(!installation.compatibility.launch_verified);
    assert!(installation.compatibility.reasons.is_empty());
}

// ===== ELF 架构解析测试 =====

/// 构造一个最小有效 ELF 文件，仅包含 e_ident magic + EI_CLASS。
fn make_test_elf(class: u8) -> Vec<u8> {
    let mut data = vec![0u8; 16];
    // ELF magic: 0x7f 'E' 'L' 'F'
    data[0] = 0x7f;
    data[1] = b'E';
    data[2] = b'L';
    data[3] = b'F';
    // EI_CLASS at offset 4
    data[4] = class;
    data
}

#[test]
fn elf_architecture_parses_32bit_elf() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_32");
    std::fs::write(&path, make_test_elf(1)).expect("测试 ELF 应写入成功");
    // ELF 解析仅在 Linux/macOS 编译时启用；Windows 上返回 None
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assert_eq!(scan::elf_architecture(&path), Some("x86"));
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    assert_eq!(scan::elf_architecture(&path), None);
}

#[test]
fn elf_architecture_parses_64bit_elf() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_64");
    std::fs::write(&path, make_test_elf(2)).expect("测试 ELF 应写入成功");
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assert_eq!(scan::elf_architecture(&path), Some("x86_64"));
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    assert_eq!(scan::elf_architecture(&path), None);
}

#[test]
fn elf_architecture_returns_none_for_non_elf() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("not_elf.txt");
    std::fs::write(&path, b"hello world").expect("测试文件应写入成功");
    assert_eq!(scan::elf_architecture(&path), None);
}

// ===== Mach-O 架构解析测试 =====

/// 构造一个最小有效 Mach-O 文件，仅包含 magic + cputype。
fn make_test_macho(magic: u32, cputype: u32) -> Vec<u8> {
    let mut data = vec![0u8; 8];
    // magic (big-endian)
    data[0..4].copy_from_slice(&magic.to_be_bytes());
    // cputype (big-endian)
    data[4..8].copy_from_slice(&cputype.to_be_bytes());
    data
}

#[test]
fn macho_architecture_parses_32bit_macho() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_32_macho");
    // 0xFEEDFACE = 32-bit Mach-O magic, cputype=7 = CPU_TYPE_X86
    std::fs::write(&path, make_test_macho(0xFEED_FACE, 7)).expect("测试 Mach-O 应写入成功");
    #[cfg(target_os = "macos")]
    assert_eq!(scan::macho_architecture(&path), Some("x86"));
    #[cfg(not(target_os = "macos"))]
    assert_eq!(scan::macho_architecture(&path), None);
}

#[test]
fn macho_architecture_parses_64bit_macho() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_64_macho");
    // 0xFEEDFACF = 64-bit Mach-O magic, cputype=0x01000007 = CPU_TYPE_X86_64
    std::fs::write(&path, make_test_macho(0xFEED_FACF, 0x01000007))
        .expect("测试 Mach-O 应写入成功");
    #[cfg(target_os = "macos")]
    assert_eq!(scan::macho_architecture(&path), Some("x86_64"));
    #[cfg(not(target_os = "macos"))]
    assert_eq!(scan::macho_architecture(&path), None);
}

#[test]
fn macho_architecture_returns_none_for_non_macho() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("not_macho.txt");
    std::fs::write(&path, b"hello world").expect("测试文件应写入成功");
    assert_eq!(scan::macho_architecture(&path), None);
}

// ===== executable_architecture 跨平台测试 =====

#[test]
fn executable_architecture_falls_through_to_elf_when_pe_fails() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test_binary");

    // 写入 ELF 文件（非 PE）
    std::fs::write(&path, make_test_elf(2)).expect("测试文件应写入成功");

    // executable_architecture 应尝试 PE 失败后，再尝试 ELF
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assert_eq!(scan::executable_architecture(&path), Some("x86_64"));
    // Windows 上 ELF 解析返回 None
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    assert_eq!(scan::executable_architecture(&path), None);
}

#[test]
fn executable_architecture_detects_pe_on_any_platform() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let path = temp_dir.path().join("test.exe");

    // 写入 PE 文件
    std::fs::write(&path, make_test_pe(0x8664)).expect("测试 PE 应写入成功");

    // PE 解析在所有平台都可用（Windows 客户端可能跨平台分发）
    assert_eq!(scan::executable_architecture(&path), Some("x86_64"));
}

// ===== is_64bit_system / platform_name 测试 =====

#[test]
fn is_64bit_system_matches_pointer_width() {
    // 编译目标决定结果
    #[cfg(target_pointer_width = "64")]
    assert!(scan::is_64bit_system());
    #[cfg(target_pointer_width = "32")]
    assert!(!scan::is_64bit_system());
}

#[test]
fn platform_name_returns_correct_value() {
    #[cfg(windows)]
    assert_eq!(scan::platform_name(), "Windows");
    #[cfg(target_os = "linux")]
    assert_eq!(scan::platform_name(), "Linux");
    #[cfg(target_os = "macos")]
    assert_eq!(scan::platform_name(), "macOS");
}
