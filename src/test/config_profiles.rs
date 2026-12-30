use super::ConfigProfileStore;
use crate::models::ConfigProfileFileCategory;
use std::fs;
use tempfile::tempdir;

fn write(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, content).expect("write test config");
}

fn write_zip(path: &std::path::Path, manifest: &serde_json::Value, files: &[(&str, &[u8])]) {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create zip parent");
    }
    let file = fs::File::create(path).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer
        .start_file("manifest.json", options)
        .expect("manifest entry");
    writer
        .write_all(manifest.to_string().as_bytes())
        .expect("write manifest");
    for (name, bytes) in files {
        writer
            .start_file(format!("files/{name}"), options)
            .expect("file entry");
        writer.write_all(bytes).expect("write file");
    }
    writer.finish().expect("finish zip");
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
fn config_profile_skips_invalid_manifest_and_rejects_traversal() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Valid\"\n",
    );

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let valid = store
        .create_from_current("ddnet", "有效配置")
        .expect("create valid profile");
    let profiles_dir = data_root.join("config_profiles/ddnet/profiles");

    // 损坏 JSON。
    let broken_dir = profiles_dir.join("broken");
    fs::create_dir_all(&broken_dir).expect("create broken dir");
    fs::write(broken_dir.join("profile.json"), "{ not json").expect("write broken manifest");

    // 路径穿越清单。
    let traversal_dir = profiles_dir.join("traversal");
    fs::create_dir_all(&traversal_dir).expect("create traversal dir");
    let traversal_manifest = serde_json::json!({
        "schema_version": 2,
        "id": "traversal",
        "client_id": "ddnet",
        "display_name": "traversal",
        "files": ["../evil.cfg"],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    });
    fs::write(
        traversal_dir.join("profile.json"),
        serde_json::to_vec_pretty(&traversal_manifest).expect("serialize traversal manifest"),
    )
    .expect("write traversal manifest");

    // 非该客户端白名单路径。
    let nonwhite_dir = profiles_dir.join("nonwhite");
    fs::create_dir_all(&nonwhite_dir).expect("create nonwhite dir");
    let nonwhite_manifest = serde_json::json!({
        "schema_version": 2,
        "id": "nonwhite",
        "client_id": "ddnet",
        "display_name": "nonwhite",
        "files": ["qmclient/settings.cfg"],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    });
    fs::write(
        nonwhite_dir.join("profile.json"),
        serde_json::to_vec_pretty(&nonwhite_manifest).expect("serialize nonwhite manifest"),
    )
    .expect("write nonwhite manifest");

    let listed = store.list_profiles().expect("list_profiles must not fail");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, valid.id);
}

#[test]
fn config_profile_import_rejects_invalid_zip() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Valid\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);

    // 导入包含路径穿越条目的 zip 必须拒绝。
    let traversal_zip = temp.path().join("traversal.zip");
    let manifest = serde_json::json!({
        "schema_version": 1,
        "id": "imported",
        "client_id": "ddnet",
        "display_name": "imported",
        "files": ["settings_ddnet.cfg"],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    });
    write_zip(&traversal_zip, &manifest, &[("../evil.cfg", b"evil")]);
    let error = store
        .import_profile(&traversal_zip.to_string_lossy(), None)
        .expect_err("traversal zip must be rejected");
    assert!(
        error.to_string().contains("非法配置方案路径"),
        "unexpected error: {error}"
    );

    // 导入清单摘要不匹配必须拒绝。
    let bad_digest_zip = temp.path().join("bad_digest.zip");
    let bad_digest_manifest = serde_json::json!({
        "schema_version": 2,
        "id": "imported",
        "client_id": "ddnet",
        "display_name": "imported",
        "files": ["settings_ddnet.cfg"],
        "file_entries": [{
            "path": "settings_ddnet.cfg",
            "size": 1,
            "sha256": "0".repeat(64),
            "category": "cfg"
        }],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    });
    write_zip(
        &bad_digest_zip,
        &bad_digest_manifest,
        &[("settings_ddnet.cfg", b"player_name \"X\"\n")],
    );
    let error = store
        .import_profile(&bad_digest_zip.to_string_lossy(), None)
        .expect_err("bad digest zip must be rejected");
    assert!(
        error.to_string().contains("大小校验失败"),
        "unexpected error: {error}"
    );
}

#[test]
fn config_profile_reads_v1_flat_profile_and_upgrades_on_sync() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Legacy\"\n",
    );

    let profile_dir = data_root.join("config_profiles/ddnet/profiles/legacy");
    write(
        &profile_dir.join("files/settings_ddnet.cfg"),
        "player_name \"Legacy\"\n",
    );
    let manifest = serde_json::json!({
        "id": "legacy",
        "client_id": "ddnet",
        "display_name": "旧版配置",
        "identity_summary": "Legacy",
        "files": ["settings_ddnet.cfg"],
        "created_at": "2025-01-01T00:00:00Z",
        "updated_at": "2025-01-01T00:00:00Z"
    });
    fs::write(
        profile_dir.join("profile.json"),
        serde_json::to_vec_pretty(&manifest).expect("serialize legacy manifest"),
    )
    .expect("write legacy manifest");

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profiles = store.list_profiles().expect("list legacy profiles");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].schema_version, 1);
    assert!(profiles[0].file_entries.is_empty());
    assert_eq!(profiles[0].files, vec!["settings_ddnet.cfg"]);

    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Changed\"\n",
    );
    store.apply("legacy").expect("apply v1 profile");
    assert_eq!(
        fs::read_to_string(config_dir.join("settings_ddnet.cfg")).expect("read applied"),
        "player_name \"Legacy\"\n"
    );

    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Synced\"\n",
    );
    let synced = store
        .sync_active("ddnet")
        .expect("sync active v1 profile")
        .expect("active profile exists");
    assert_eq!(synced.schema_version, 2);
    assert_eq!(synced.file_entries.len(), 1);
    assert_eq!(synced.file_entries[0].path, "settings_ddnet.cfg");
    assert_eq!(
        synced.file_entries[0].category,
        ConfigProfileFileCategory::Cfg
    );
}
