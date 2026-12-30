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

fn write_qmclient_excluded_files(config_dir: &std::path::Path) {
    let excluded = [
        ("qmclient/cache/settings/runtime_metadata.cfg", "cache"),
        ("qmclient/runtime/logs/qm_flash.log", "runtime"),
        ("qmclient/content/rank1/demos/demo.map", "demo"),
        ("qmclient/content/lyrics/a.txt", "lyric"),
        ("qmclient/content/chat_logs/a.txt", "chat"),
        ("qmclient/config/packages/notes.txt", "not a package"),
        ("qmclient/config/packages/cache.qmconfig.bak", "bak"),
        ("dumps/dump.txt", "dump"),
        ("fonts/fonts_store/font.ttf", "font"),
    ];
    for (relative, content) in excluded {
        write(&config_dir.join(relative), content);
    }
}

fn apply_qmclient_changes(config_dir: &std::path::Path) {
    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"Changed\"\n",
    );
    write(
        &config_dir.join("qmclient/config/credentials/title_token.txt"),
        "new-token",
    );
    fs::remove_file(config_dir.join("qmclient/config/packages/nested/b.qmconfig"))
        .expect("remove nested package");
    write(
        &config_dir.join("qmclient/config/packages/extra.qmconfig"),
        "extra-package",
    );
    write(
        &config_dir.join("qmclient/state/statistics.json"),
        "{\"time\":2}",
    );
}

#[test]
fn config_profile_qmclient_collects_whitelist_and_excludes_cache() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"DDNetPlayer\"\n",
    );
    write_qmclient_fixture(&config_dir);
    write_qmclient_excluded_files(&config_dir);

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "Qm 配置")
        .expect("create qmclient profile");
    assert_eq!(profile.schema_version, 2);
    assert_eq!(profile.client_id, "qmclient");
    assert_eq!(
        profile.identity_summary.as_deref(),
        Some("QmPlayer · QmClan")
    );

    let expected = vec![
        "ddnet-saves.txt",
        "input_overlay.json",
        "qmclient/config/credentials/developer_token.txt",
        "qmclient/config/credentials/playtime_client_id.txt",
        "qmclient/config/credentials/title_token.txt",
        "qmclient/config/credentials/voice_machine_id.txt",
        "qmclient/config/packages/a.qmconfig",
        "qmclient/config/packages/nested/b.qmconfig",
        "qmclient/config/qmclient_chatbinds.cfg",
        "qmclient/config/qmclient_profiles.cfg",
        "qmclient/config/qmclient_warlist.cfg",
        "qmclient/settings.cfg",
        "qmclient/state/maps/categories.json",
        "qmclient/state/maps/history.json",
        "qmclient/state/maps/local_tags.txt",
        "qmclient/state/maps/notes.json",
        "qmclient/state/statistics.json",
    ];
    assert_eq!(profile.files, expected);
    assert_eq!(profile.file_entries.len(), expected.len());
    assert_qmclient_file_categories(&profile);

    let manifest_json = serde_json::to_string(&profile).expect("serialize profile");
    assert!(manifest_json.contains("\"machine_local\""));
    let profile_dir = data_root
        .join("config_profiles/qmclient/profiles")
        .join(&profile.id);
    assert!(profile_dir
        .join("files/qmclient/config/credentials/title_token.txt")
        .is_file());
    assert!(!profile_dir.join("files/title_token.txt").exists());
    let on_disk_manifest =
        fs::read_to_string(profile_dir.join("profile.json")).expect("read manifest");
    assert!(!on_disk_manifest.contains("secret-title-token"));
}

fn assert_qmclient_file_categories(profile: &crate::models::ConfigProfile) {
    let entry = |path: &str| {
        profile
            .file_entries
            .iter()
            .find(|entry| entry.path == path)
            .expect("file entry")
    };
    let expected = [
        (
            "qmclient/config/credentials/voice_machine_id.txt",
            ConfigProfileFileCategory::MachineLocal,
        ),
        (
            "qmclient/config/credentials/title_token.txt",
            ConfigProfileFileCategory::Credential,
        ),
        (
            "qmclient/config/packages/nested/b.qmconfig",
            ConfigProfileFileCategory::Content,
        ),
        ("qmclient/settings.cfg", ConfigProfileFileCategory::Cfg),
        ("ddnet-saves.txt", ConfigProfileFileCategory::State),
    ];
    for (path, category) in expected {
        assert_eq!(entry(path).category, category, "category for {path}");
    }
}

#[test]
fn config_profile_qmclient_machine_local_requires_explicit_confirmation() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write_qmclient_fixture(&config_dir);
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "Qm 配置")
        .expect("create qmclient profile");
    let machine_path = config_dir.join("qmclient/config/credentials/voice_machine_id.txt");
    write(&machine_path, "other-machine-id");
    store
        .apply_with_options(&profile.id, false)
        .expect("apply without machine local");
    assert_eq!(
        fs::read_to_string(&machine_path).expect("read machine id"),
        "other-machine-id",
        "默认应用不能覆盖本机机器标识"
    );
    store
        .apply_with_options(&profile.id, true)
        .expect("apply with machine local");
    assert_eq!(
        fs::read_to_string(&machine_path).expect("read machine id"),
        "machine-id"
    );
}

#[test]
fn config_profile_rejects_skipped_machine_only_apply_without_clearing_config() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("qmclient/config/credentials/voice_machine_id.txt"),
        "only-machine-id",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "仅机器文件")
        .expect("create profile");
    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"KeepMe\"\n",
    );
    let error = store
        .apply_with_options(&profile.id, false)
        .expect_err("过滤后为空必须拒绝应用");
    assert!(error.to_string().contains("只包含机器本地文件"));
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/settings.cfg")).expect("read settings"),
        "player_name \"KeepMe\"\n"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/config/credentials/voice_machine_id.txt"))
            .expect("read machine id"),
        "only-machine-id"
    );
}

#[test]
fn config_profile_qmclient_portable_root_is_used() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let portable_root = temp.path().join("QmClient/profile");
    write(
        &portable_root.join("qmclient/settings.cfg"),
        "player_name \"Portable\"\n",
    );
    let mut roots = std::collections::BTreeMap::new();
    roots.insert("qmclient".to_string(), portable_root.clone());
    let store = ConfigProfileStore::new(&data_root, &config_root).with_portable_roots(roots);
    assert_eq!(
        store.config_dir("qmclient").expect("config dir"),
        portable_root
    );
    let profile = store
        .create_from_current("qmclient", "便携配置")
        .expect("create portable profile");
    assert_eq!(profile.identity_summary.as_deref(), Some("Portable"));
}

#[test]
fn temp_session_snapshot_restores_config_and_syncs_active_profile() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"Before\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_and_activate("qmclient", "临时会话")
        .expect("create active profile");
    store
        .save_session_snapshot("qmclient", "install-1")
        .expect("save snapshot");
    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"During\"\n",
    );
    assert!(store
        .restore_session_snapshot("install-1")
        .expect("restore snapshot"));
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/settings.cfg")).expect("read settings"),
        "player_name \"Before\"\n"
    );
    let updated = store
        .list_profiles()
        .expect("list profiles")
        .into_iter()
        .find(|item| item.id == profile.id)
        .expect("profile exists");
    assert_eq!(
        store
            .config_dir("qmclient")
            .expect("config dir")
            .join("qmclient/settings.cfg"),
        config_dir.join("qmclient/settings.cfg")
    );
    assert!(updated.is_active);
}

#[test]
fn config_profile_qmclient_shares_ddnet_root_without_teeworlds_fallback() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let teeworlds_dir = config_root.join("Teeworlds");
    write(&teeworlds_dir.join("settings.cfg"), "player_name \"Tee\"\n");
    let store = ConfigProfileStore::new(&data_root, &config_root);

    assert_eq!(
        store.config_dir("qmclient").expect("qmclient config dir"),
        config_root.join("DDNet")
    );
    assert_eq!(
        store.config_dir("ddnet").expect("ddnet config dir"),
        teeworlds_dir
    );
    assert_eq!(
        store.config_dir("teeworlds").expect("teeworlds config dir"),
        teeworlds_dir
    );
    assert!(store.config_dir("unknown_client").is_err());
}

#[test]
fn config_profile_qmclient_apply_and_restore_roundtrip() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write_qmclient_fixture(&config_dir);
    write(&config_dir.join("qmclient/unknown.txt"), "keep-unknown");
    write(&config_dir.join("qmclient/cache/keep.txt"), "keep-cache");

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "Qm 主配置")
        .expect("create qmclient profile");

    // 修改当前配置，并新增一个白名单内配置包与未知文件。
    apply_qmclient_changes(&config_dir);

    let applied = store.apply(&profile.id).expect("apply qmclient profile");
    assert!(applied.is_active);
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/settings.cfg")).expect("read settings"),
        "player_name \"QmPlayer\"\nplayer_clan \"QmClan\"\n"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/config/credentials/title_token.txt"))
            .expect("read token"),
        "secret-title-token"
    );
    assert!(config_dir
        .join("qmclient/config/packages/nested/b.qmconfig")
        .is_file());
    assert!(!config_dir
        .join("qmclient/config/packages/extra.qmconfig")
        .exists());
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/unknown.txt")).expect("unknown preserved"),
        "keep-unknown"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/cache/keep.txt")).expect("cache preserved"),
        "keep-cache"
    );

    let backups = store.list_backups("qmclient").expect("list backups");
    let pre_apply = backups
        .iter()
        .find(|backup| backup.reason.contains("应用方案前"))
        .expect("pre-apply backup");
    assert!(pre_apply
        .files
        .contains(&"qmclient/config/credentials/title_token.txt".to_string()));
    assert!(pre_apply
        .files
        .contains(&"qmclient/config/packages/extra.qmconfig".to_string()));
}

#[test]
fn config_profile_qmclient_restore_backup_roundtrip() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write_qmclient_fixture(&config_dir);
    write(&config_dir.join("qmclient/unknown.txt"), "keep-unknown");
    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "Qm 主配置")
        .expect("create qmclient profile");
    apply_qmclient_changes(&config_dir);
    store.apply(&profile.id).expect("apply qmclient profile");
    let pre_apply = store
        .list_backups("qmclient")
        .expect("list backups")
        .into_iter()
        .find(|backup| backup.reason.contains("应用方案前"))
        .expect("pre-apply backup");

    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"BeforeRestore\"\n",
    );
    store
        .restore_backup("qmclient", &pre_apply.id)
        .expect("restore qmclient backup");
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/settings.cfg")).expect("read settings"),
        "player_name \"Changed\"\n"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/config/credentials/title_token.txt"))
            .expect("read token"),
        "new-token"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/config/packages/extra.qmconfig"))
            .expect("read extra package"),
        "extra-package"
    );
    assert!(!config_dir
        .join("qmclient/config/packages/nested/b.qmconfig")
        .exists());
    assert_eq!(
        fs::read_to_string(config_dir.join("qmclient/unknown.txt")).expect("unknown preserved"),
        "keep-unknown"
    );
}

#[test]
fn config_profile_rejects_tampered_or_truncated_files() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"A\"\n",
    );
    write(&config_dir.join("autoexec.cfg"), "bind x \"say a\"\n");

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("ddnet", "摘要校验")
        .expect("create profile");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Current\"\n",
    );
    let stored = data_root
        .join("config_profiles/ddnet/profiles")
        .join(&profile.id)
        .join("files/settings_ddnet.cfg");

    // 等长内容篡改 -> 摘要不匹配。
    write(&stored, "player_name \"X\"\n");
    let error = store
        .apply(&profile.id)
        .expect_err("tampered file must be rejected");
    assert!(
        error.to_string().contains("摘要校验失败"),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("settings_ddnet.cfg")).expect("read current"),
        "player_name \"Current\"\n"
    );

    // 截断 -> 大小不匹配。
    write(&stored, "player_name \"A\"\n");
    write(&stored, "player_name");
    let error = store
        .apply(&profile.id)
        .expect_err("truncated file must be rejected");
    assert!(
        error.to_string().contains("大小校验失败"),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read_to_string(config_dir.join("settings_ddnet.cfg")).expect("read current"),
        "player_name \"Current\"\n"
    );

    // 活动方案在同步前同样校验摘要。
    write(&stored, "player_name \"A\"\n");
    store.apply(&profile.id).expect("apply clean profile");
    write(&stored, "player_name \"X\"\n");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"New\"\n",
    );
    let error = store
        .sync_active("ddnet")
        .expect_err("sync with tampered active profile must be rejected");
    assert!(
        error.to_string().contains("摘要校验失败"),
        "unexpected error: {error}"
    );
}

#[test]
fn config_backup_restore_rejects_tampered_content() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write(
        &config_dir.join("settings_ddnet.cfg"),
        "player_name \"Origin\"\n",
    );
    let store = ConfigProfileStore::new(&data_root, &config_root);
    store
        .create_from_current("ddnet", "备份校验")
        .expect("create profile");
    let backup = store
        .list_backups("ddnet")
        .expect("list backups")
        .into_iter()
        .find(|backup| backup.reason.contains("创建方案前"))
        .expect("pre-create backup");
    let backup_file = data_root
        .join("config_profiles/ddnet/backups")
        .join(&backup.id)
        .join("files/settings_ddnet.cfg");
    write(&backup_file, "player_name \"EvilXX\"\n");

    let error = store
        .restore_backup("ddnet", &backup.id)
        .expect_err("tampered backup must be rejected");
    assert!(
        error.to_string().contains("摘要校验失败"),
        "unexpected error: {error}"
    );
}

#[test]
fn config_profile_qmclient_export_import_roundtrip() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    let config_dir = config_root.join("DDNet");
    write_qmclient_fixture(&config_dir);

    let store = ConfigProfileStore::new(&data_root, &config_root);
    let profile = store
        .create_from_current("qmclient", "Qm 配置")
        .expect("create qmclient profile");
    let export_path = temp.path().join("exports/qmclient.zip");
    store
        .export_profile(&profile.id, Some(&export_path.to_string_lossy()))
        .expect("export qmclient profile");

    {
        let file = fs::File::open(&export_path).expect("open export zip");
        let mut archive = zip::ZipArchive::new(file).expect("read export zip");
        let names: Vec<String> = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("zip entry")
                    .name()
                    .expect("zip entry name")
                    .to_string()
            })
            .collect();
        assert!(names.contains(&"files/qmclient/config/credentials/title_token.txt".to_string()));
        assert!(names.contains(&"files/qmclient/config/packages/nested/b.qmconfig".to_string()));
        assert!(names.contains(&"manifest.json".to_string()));
    }

    let imported = store
        .import_profile(&export_path.to_string_lossy(), Some("导入 Qm 配置"))
        .expect("import qmclient profile");
    assert_eq!(imported.client_id, "qmclient");
    assert_eq!(imported.schema_version, 2);
    assert_eq!(imported.files, profile.files);
    assert_eq!(imported.file_entries, profile.file_entries);
    assert_eq!(
        imported.identity_summary.as_deref(),
        Some("QmPlayer · QmClan")
    );
}

#[test]
fn config_profile_detects_qmclient_only_when_enabled() {
    let temp = tempdir().expect("temp dir");
    let data_root = temp.path().join("data");
    let config_root = temp.path().join("config");
    write(
        &config_root.join("DDNet/qmclient/settings.cfg"),
        "player_name \"QmDetect\"\n",
    );

    let store = ConfigProfileStore::new(&data_root, &config_root);
    store
        .ensure_detected_profiles(true)
        .expect("legacy detection without qmclient");
    assert!(store.list_profiles().expect("list profiles").is_empty());

    store
        .ensure_detected_profiles_with_clients(true, true)
        .expect("detection with qmclient");
    let profiles = store.list_profiles().expect("list profiles");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].client_id, "qmclient");
    assert_eq!(profiles[0].files, vec!["qmclient/settings.cfg".to_string()]);
}

fn write_qmclient_fixture(config_dir: &std::path::Path) {
    write(
        &config_dir.join("qmclient/settings.cfg"),
        "player_name \"QmPlayer\"\nplayer_clan \"QmClan\"\n",
    );
    write(
        &config_dir.join("qmclient/config/qmclient_profiles.cfg"),
        "add_profile 1 2\n",
    );
    write(
        &config_dir.join("qmclient/config/qmclient_chatbinds.cfg"),
        "bind x \"say hi\"\n",
    );
    write(
        &config_dir.join("qmclient/config/qmclient_warlist.cfg"),
        "war 1\n",
    );
    write(
        &config_dir.join("qmclient/config/credentials/title_token.txt"),
        "secret-title-token",
    );
    write(
        &config_dir.join("qmclient/config/credentials/developer_token.txt"),
        "secret-dev-token",
    );
    write(
        &config_dir.join("qmclient/config/credentials/playtime_client_id.txt"),
        "client-id",
    );
    write(
        &config_dir.join("qmclient/config/credentials/voice_machine_id.txt"),
        "machine-id",
    );
    write(
        &config_dir.join("qmclient/config/packages/a.qmconfig"),
        "package-a",
    );
    write(
        &config_dir.join("qmclient/config/packages/nested/b.qmconfig"),
        "package-b",
    );
    write(
        &config_dir.join("qmclient/state/statistics.json"),
        "{\"time\":1}",
    );
    write(
        &config_dir.join("qmclient/state/maps/categories.json"),
        "{}",
    );
    write(&config_dir.join("qmclient/state/maps/history.json"), "{}");
    write(&config_dir.join("qmclient/state/maps/notes.json"), "{}");
    write(
        &config_dir.join("qmclient/state/maps/local_tags.txt"),
        "tags",
    );
    write(&config_dir.join("ddnet-saves.txt"), "saves");
    write(&config_dir.join("input_overlay.json"), "overlay");
}
