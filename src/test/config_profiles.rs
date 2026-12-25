use super::ConfigProfileStore;
use crate::service::Backend;
use std::fs;
use tempfile::tempdir;

fn write(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, content).expect("write test config");
}

#[test]
fn config_profile_create_apply_and_auto_backup() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "name \"Alice\"\nclan \"TeamA\"\nsnd_volume 80\n",
    );
    write(
        &config_dir.join("autoexec.cfg"),
        "bind x \"toggle cl_showfps\"\n",
    );

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let alice = store
        .create_from_current("ddnet", "主配置")
        .expect("create profile");
    assert_eq!(alice.display_name, "主配置");
    assert_eq!(alice.files, vec!["autoexec.cfg", "settings_ddnet.cfg"]);
    assert_eq!(alice.identity_summary.as_deref(), Some("Alice · TeamA"));
    assert!(!alice.is_active);

    write(&config_dir.join("settings_ddnet.cfg"), "name \"Bob\"\n");
    fs::remove_file(config_dir.join("autoexec.cfg")).expect("remove autoexec");

    let applied = store.apply(&alice.id).expect("apply profile");
    assert!(applied.is_active);
    assert_eq!(
        fs::read_to_string(config_dir.join("settings_ddnet.cfg")).expect("read settings"),
        "name \"Alice\"\nclan \"TeamA\"\nsnd_volume 80\n"
    );
    assert!(config_dir.join("autoexec.cfg").is_file());
    let backups = store.list_backups("ddnet").expect("list backups");
    assert!(backups
        .iter()
        .any(|backup| backup.reason.contains("应用方案前")));
    assert!(backups.iter().all(|backup| backup.client_id == "ddnet"));
}

#[test]
fn config_profile_sync_active_writes_back_and_backups() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(&config_dir.join("settings_ddnet.cfg"), "name \"Old\"\n");

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("ddnet", "配置")
        .expect("create profile");
    store.apply(&profile.id).expect("apply profile");
    write(&config_dir.join("settings_ddnet.cfg"), "name \"New\"\n");

    let synced = store
        .sync_active("ddnet")
        .expect("sync active")
        .expect("active profile exists");
    assert_eq!(synced.identity_summary.as_deref(), Some("New"));
    assert!(store
        .list_backups("ddnet")
        .expect("list backups")
        .iter()
        .any(|backup| backup.reason.contains("回写活动方案")));
}

#[test]
fn config_profile_auto_detects_existing_shared_config() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"ExistingPlayer\"\nplayer_clan \"Clan\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    store
        .ensure_detected_profiles(true)
        .expect("detect existing config");
    let profiles = store.list_profiles().expect("list profiles");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].client_id, "ddnet");
    assert_eq!(profiles[0].display_name, "默认配置");
    assert_eq!(
        profiles[0].identity_summary.as_deref(),
        Some("ExistingPlayer · Clan")
    );
    assert!(profiles[0].is_active);
    assert_eq!(profiles[0].files, vec!["settings_ddnet.cfg"]);
}

#[test]
fn config_profile_auto_detect_hides_teeworlds_until_installed() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    fs::create_dir_all(config_root.join("DDNet")).expect("create ddnet dir");
    write(
        &config_root.join("Teeworlds").join("settings.cfg"),
        "player_name \"Tee\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    store
        .ensure_detected_profiles(false)
        .expect("detect without teeworlds");
    assert!(store.list_profiles().expect("list").is_empty());

    store
        .ensure_detected_profiles(true)
        .expect("detect with teeworlds");
    let profiles = store.list_profiles().expect("list");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].client_id, "teeworlds");
}

#[test]
fn config_profile_ddnet_falls_back_to_existing_teeworlds_dir() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let teeworlds_dir = config_root.join("Teeworlds");
    write(
        &teeworlds_dir.join("settings.cfg"),
        "player_name \"Fallback\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);

    assert_eq!(
        store.config_dir("ddnet").expect("config dir"),
        teeworlds_dir
    );
    let profile = store
        .create_from_current("ddnet", "回退配置")
        .expect("create from fallback");
    assert_eq!(profile.files, vec!["settings.cfg"]);

    write(
        &config_root.join("DDNet").join("settings_ddnet.cfg"),
        "player_name \"Primary\"\n",
    );
    assert_eq!(
        store.config_dir("ddnet").expect("config dir"),
        config_root.join("DDNet")
    );
}

#[test]
fn config_profile_restore_backup_and_create_new_active() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"A\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let first = store
        .create_and_activate("ddnet", "默认配置")
        .expect("create first");
    assert!(first.is_active);
    assert_eq!(first.display_name, "默认配置");

    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"B\"\n",
    );
    let second = store
        .create_and_activate("ddnet", "竞速配置")
        .expect("create second");
    assert!(second.is_active);
    let profiles = store.list_profiles().expect("list profiles");
    let first_saved = profiles
        .iter()
        .find(|profile| profile.id == first.id)
        .expect("first profile");
    assert_eq!(first_saved.identity_summary.as_deref(), Some("B"));

    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"C\"\n",
    );
    let backup = store
        .list_backups("ddnet")
        .expect("list backups")
        .into_iter()
        .find(|backup| backup.reason.contains("创建方案前自动备份"))
        .expect("pre-create backup");
    store
        .restore_backup("ddnet", &backup.id)
        .expect("restore backup");
    assert_eq!(
        fs::read_to_string(config_dir.join("settings_ddnet.cfg")).expect("read restored"),
        "player_name \"B\"\n"
    );
    assert!(store
        .list_backups("ddnet")
        .expect("list backups")
        .iter()
        .any(|backup| backup.reason.contains("恢复配置备份前自动备份")));

    let renamed = store.rename(&second.id, "疾速配置").expect("rename");
    assert_eq!(renamed.display_name, "疾速配置");
    let copied = store
        .duplicate(&second.id, Some("疾速配置 副本"))
        .expect("duplicate");
    assert_eq!(copied.display_name, "疾速配置 副本");
    assert!(!copied.is_active);
}

#[test]
fn config_profile_export_import_roundtrip() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("Teeworlds");
    write(
        &config_dir.join("settings_tee.cfg"),
        "name \"Tee\"\nclan \"Clan\"\n",
    );

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("teeworlds", "Tee 配置")
        .expect("create profile");
    let export_path = temp.path().join("exports").join("tee.zip");
    let exported = store
        .export_profile(&profile.id, Some(&export_path.to_string_lossy()))
        .expect("export profile");
    assert!(exported.ends_with("tee.zip"));
    assert!(export_path.is_file());

    let imported = store
        .import_profile(&export_path.to_string_lossy(), Some("导入配置"))
        .expect("import profile");
    assert_eq!(imported.display_name, "导入配置");
    assert_eq!(imported.client_id, "teeworlds");
    assert_eq!(imported.files, vec!["settings_tee.cfg"]);
    assert_eq!(imported.identity_summary.as_deref(), Some("Tee · Clan"));
    assert_ne!(imported.id, profile.id);
    assert!(!imported.is_active);
    assert_eq!(store.list_profiles().expect("list profiles").len(), 2);
}

#[test]
fn delete_config_profile_auto_unbinds_instances() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    write(
        &config_root.join("DDNet").join("settings_ddnet.cfg"),
        "player_name \"DYL\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("ddnet", "待删除配置")
        .expect("create profile");

    let backend = Backend::open(&data_root, &temp.path().join("cache")).expect("backend");
    let client_dir = temp.path().join("Games").join("DDNet");
    fs::create_dir_all(client_dir.join("data")).expect("client data");
    fs::write(client_dir.join("DDNet.exe"), b"MZ").expect("client exe");
    fs::write(client_dir.join("storage.cfg"), b"").expect("storage");
    let client = backend
        .import_existing_client_instance(&client_dir.to_string_lossy())
        .expect("import client");
    let bound = backend
        .set_client_config_profile(&client.id, Some(&profile.id))
        .expect("bind profile");
    assert_eq!(
        bound.config_profile_id.as_deref(),
        Some(profile.id.as_str())
    );

    backend
        .delete_config_profile(&profile.id)
        .expect("delete profile");

    assert!(store
        .list_profiles()
        .expect("list profiles")
        .iter()
        .all(|item| item.id != profile.id));
    let remaining = backend.list_clients().expect("list clients");
    assert_eq!(remaining.len(), 1);
    assert!(remaining[0].config_profile_id.is_none());
}
