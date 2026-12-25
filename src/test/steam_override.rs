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

    let error = backend
        .restore_steam_official_override(&install.to_string_lossy())
        .expect_err("Steam 已更新后不能用旧备份倒灌");
    assert!(error.to_string().contains("不是第三方覆盖生效状态"));
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read official updated"),
        "official-updated"
    );

    // 覆盖生效状态下仍可正常恢复覆盖前官方备份。
    backend
        .install_steam_third_party_override(&install.to_string_lossy(), &package.to_string_lossy())
        .expect("reinstall override");
    let restored = backend
        .restore_steam_official_override(&install.to_string_lossy())
        .expect("restore official");
    assert_eq!(restored.state, crate::models::SteamOverrideState::Official);
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("read official"),
        "official-updated"
    );
}

#[test]
fn steam_override_restore_preserves_steam_updated_files_and_removes_added() {
    let temp = tempdir().expect("temp dir");
    let backend =
        Backend::open(&temp.path().join("data"), &temp.path().join("cache")).expect("backend");
    let install = temp
        .path()
        .join("Steam")
        .join("steamapps")
        .join("common")
        .join("ddnet");
    fs::create_dir_all(install.join("data")).expect("install data");
    fs::write(install.join("DDNet.exe"), "official-ddnet").expect("exe");
    fs::write(install.join("storage.cfg"), "official-storage").expect("storage");
    fs::write(install.join("data").join("shared.txt"), "official-data").expect("shared");
    let package = temp.path().join("qmclient");
    fs::create_dir_all(package.join("data")).expect("package data");
    fs::write(package.join("DDNet.exe"), "third-party-exe").expect("pkg exe");
    fs::write(package.join("storage.cfg"), "third-party-storage").expect("pkg storage");
    fs::write(package.join("data").join("shared.txt"), "third-party-data").expect("pkg shared");
    fs::write(package.join("extra.txt"), "third-party-extra").expect("pkg extra");

    backend
        .install_steam_third_party_override(&install.to_string_lossy(), &package.to_string_lossy())
        .expect("install override");
    backend
        .set_steam_override_auto_reapply(&install.to_string_lossy(), true)
        .expect("enable auto");
    fs::write(install.join("DDNet.exe"), "official-updated").expect("steam exe update");

    backend
        .reapply_steam_override_if_needed(&install.to_string_lossy())
        .expect("reapply");
    backend
        .restore_steam_official_override(&install.to_string_lossy())
        .expect("restore");

    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("exe"),
        "official-updated"
    );
    assert_eq!(
        fs::read_to_string(install.join("storage.cfg")).expect("storage"),
        "official-storage"
    );
    assert_eq!(
        fs::read_to_string(install.join("data").join("shared.txt")).expect("shared"),
        "official-data"
    );
    assert!(!install.join("extra.txt").exists());
}

#[test]
fn steam_override_reapply_rejects_corrupted_cache_before_touching_install() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let backend = Backend::open(&data_root, &temp.path().join("cache")).expect("backend");
    let install = temp
        .path()
        .join("Steam")
        .join("steamapps")
        .join("common")
        .join("ddnet");
    create_client_dir(&install, "DDNet.exe", "official-ddnet");
    let package = temp.path().join("qmclient");
    create_client_dir(&package, "DDNet.exe", "third-party-exe");
    backend
        .install_steam_third_party_override(&install.to_string_lossy(), &package.to_string_lossy())
        .expect("install override");
    backend
        .set_steam_override_auto_reapply(&install.to_string_lossy(), true)
        .expect("enable auto");
    let cache_exe = data_root
        .join("steam_overrides")
        .join(super::stable_path_key(
            &fs::canonicalize(&install).expect("canonical"),
        ))
        .join("package")
        .join("DDNet.exe");
    fs::write(&cache_exe, "corrupted-cache").expect("corrupt cache");
    fs::write(install.join("DDNet.exe"), "official-updated").expect("steam update");

    let error = backend
        .reapply_steam_override_if_needed(&install.to_string_lossy())
        .expect_err("corrupt cache must be rejected");
    assert!(error.to_string().contains("哈希不一致"));
    assert_eq!(
        fs::read_to_string(install.join("DDNet.exe")).expect("exe"),
        "official-updated"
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
