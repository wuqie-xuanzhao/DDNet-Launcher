use crate::service::Backend;
use std::fs;
use tempfile::tempdir;

fn create_client_dir(root: &std::path::Path, exe: &str, exe_content: &str) {
    fs::create_dir_all(root.join("data")).expect("create data dir");
    fs::write(root.join("storage.cfg"), "add_path $USERDIR\n").expect("write storage.cfg");
    fs::write(root.join(exe), exe_content).expect("write exe");
}

#[test]
fn steam_override_backup_restore_and_default_auto_off() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let cache_root = temp.path().join("cache");
    let backend = Backend::open(&data_root, &cache_root).expect("open backend");

    let install = temp
        .path()
        .join("Steam")
        .join("steamapps")
        .join("common")
        .join("ddnet");
    create_client_dir(&install, "DDNet.exe", "official-ddnet");
    let package = temp.path().join("qmclient");
    create_client_dir(&package, "DDNet.exe", "qmclient-binary");

    let state = backend
        .install_steam_third_party_override(&install.to_string_lossy(), &package.to_string_lossy())
        .expect("install override");
    assert_eq!(state.state, crate::models::SteamOverrideState::Overridden);
    let record = state.record.expect("record");
    assert!(!record.auto_reapply, "auto reapply must default off");
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read exe"),
        "qmclient-binary"
    );

    // 模拟 Steam 更新/校验把官方 DDNet 写回。
    fs::write(install.join("DDNet.exe"), "official-updated").expect("simulate steam update");
    let invalidated = backend
        .steam_override_inspection(&install.to_string_lossy())
        .expect("inspect");
    assert_eq!(
        invalidated.state,
        crate::models::SteamOverrideState::Invalidated
    );
    assert!(invalidated.message.contains("默认关闭"));

    let not_reapplied = backend
        .reapply_steam_override_if_needed(&install.to_string_lossy())
        .expect("reapply disabled");
    assert_eq!(
        not_reapplied.state,
        crate::models::SteamOverrideState::Invalidated
    );
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read exe"),
        "official-updated"
    );

    let restored = backend
        .restore_steam_official_override(&install.to_string_lossy())
        .expect("restore official");
    assert_eq!(restored.state, crate::models::SteamOverrideState::Official);
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read official"),
        "official-ddnet"
    );
}

#[test]
fn steam_override_auto_reapply_when_enabled() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let cache_root = temp.path().join("cache");
    let backend = Backend::open(&data_root, &cache_root).expect("open backend");

    let install = temp
        .path()
        .join("Steam")
        .join("steamapps")
        .join("common")
        .join("ddnet");
    create_client_dir(&install, "DDNet.exe", "official-ddnet");
    let package = temp.path().join("taterclient");
    create_client_dir(&package, "DDNet.exe", "tater-binary");

    backend
        .install_steam_third_party_override(&install.to_string_lossy(), &package.to_string_lossy())
        .expect("install override");
    backend
        .set_steam_override_auto_reapply(&install.to_string_lossy(), true)
        .expect("enable auto reapply");
    fs::write(install.join("DDNet.exe"), "official-updated").expect("simulate steam update");

    let result = backend
        .reapply_steam_override_if_needed(&install.to_string_lossy())
        .expect("auto reapply");
    assert_eq!(result.state, crate::models::SteamOverrideState::Overridden);
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read exe"),
        "tater-binary"
    );
}
