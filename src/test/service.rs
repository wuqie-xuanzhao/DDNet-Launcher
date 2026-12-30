use super::*;

#[test]
fn quick_launch_requires_default_client() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let error = backend
        .launch_default_client()
        .expect_err("未设置默认客户端时应拒绝启动");
    assert!(error.to_string().contains("default client"));
}

/// 创建可用于校验的最小客户端目录。
fn make_client_dir(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("data")).expect("创建 data");
    std::fs::write(dir.join("DDNet.exe"), b"fake-exe").expect("写入 exe");
    std::fs::write(dir.join("storage.cfg"), b"").expect("写入 storage.cfg");
    dir
}

#[test]
fn rename_client_persists_custom_name() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let client_dir = make_client_dir(dir.path(), "MyCustomClient");
    let saved = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, None)
        .expect("保存客户端");
    assert_eq!(saved.client_id, "third_party");
    assert_eq!(saved.display_name, "MyCustomClient");

    let renamed = backend
        .rename_client_installation(&saved.id, "  我的客户端 ")
        .expect("重命名");
    assert_eq!(renamed.display_name, "我的客户端");
    assert_eq!(renamed.custom_name.as_deref(), Some("我的客户端"));

    let saved_again = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, None)
        .expect("重新保存");
    assert_eq!(saved_again.custom_name.as_deref(), Some("我的客户端"));
    assert_eq!(saved_again.display_name, "我的客户端");
}

#[test]
fn import_with_custom_name_persists_override() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let client_dir = make_client_dir(dir.path(), "UnknownFork");
    let saved = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, Some("自定义名"))
        .expect("导入客户端");
    assert_eq!(saved.display_name, "自定义名");
    assert_eq!(saved.custom_name.as_deref(), Some("自定义名"));
    assert!(
        backend
            .registry
            .lookup_fingerprint_by_hash(saved.exe_sha256.as_deref().expect("exe 指纹"))
            .expect("查询指纹")
            .is_none(),
        "自定义名称不应写入全局指纹"
    );
}

#[test]
fn rename_client_rejects_blank_name() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let client_dir = make_client_dir(dir.path(), "ClientA");
    let saved = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, None)
        .expect("保存客户端");
    assert!(backend
        .rename_client_installation(&saved.id, "   ")
        .is_err());
}

#[test]
fn migrate_legacy_database_snapshots_sqlite_once_without_overwriting_target() {
    let dir = tempfile::tempdir().expect("临时目录");
    let legacy = dir.path().join("ddnet-manager.sqlite");
    let target = dir.path().join("ddnet-launcher.sqlite");
    let legacy_conn = rusqlite::Connection::open(&legacy).expect("创建旧数据库");
    legacy_conn
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA wal_autocheckpoint = 0;
             CREATE TABLE marker (value TEXT NOT NULL);
             INSERT INTO marker VALUES ('legacy-data');",
        )
        .expect("写入旧数据库数据");
    assert!(
        append_path_suffix(&legacy, "-wal").exists(),
        "旧库连接存活时 WAL 侧车应存在并包含未检查点事务"
    );

    migrate_legacy_database(&legacy, &target).expect("迁移旧数据库");
    {
        let migrated = rusqlite::Connection::open(&target).expect("打开新数据库");
        let value: String = migrated
            .query_row("SELECT value FROM marker LIMIT 1", [], |row| row.get(0))
            .expect("读取迁移数据");
        assert_eq!(value, "legacy-data");
    }
    assert!(legacy.exists(), "旧数据库应保留作为备份");
    drop(legacy_conn);

    let before = std::fs::metadata(&target).expect("新数据库存在").len();
    // 修改目标后再次迁移不应覆盖。
    {
        let conn = rusqlite::Connection::open(&target).expect("打开新数据库");
        conn.execute("INSERT INTO marker VALUES ('new-data')", [])
            .expect("写入新数据");
    }
    migrate_legacy_database(&legacy, &target).expect("不应覆盖已有新数据库");
    let conn = rusqlite::Connection::open(&target).expect("重新打开新数据库");
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM marker", [], |row| row.get(0))
        .expect("统计新库行数");
    assert_eq!(count, 2);
    assert!(before > 0);
}

#[test]
fn update_policy_filters_skipped_pinned_and_notify_only() {
    let base = crate::models::ClientUpdateCheck {
        client_id: "qmclient".to_string(),
        channel: "stable".to_string(),
        current_version: Some("4.1".to_string()),
        latest_version: "4.2".to_string(),
        asset: crate::models::UpdateAsset {
            platform: "windows-x86_64".to_string(),
            asset_url: "https://example.test/QmClient-windows.7z".to_string(),
            sha256: "a".repeat(64),
            size: 1,
        },
        needs_update: true,
        source_kind: crate::models::UpdateSourceKind::GithubRelease,
        action: crate::models::UpdateAction::Download,
        action_url: None,
        message: None,
        reason: crate::models::UpdateCheckReason::None,
    };
    let mut skipped = base.clone();
    let policy = crate::models::ClientAutoUpdatePolicy {
        skipped_version: Some("4.2".to_string()),
        ..Default::default()
    };
    apply_client_update_policy(&mut skipped, &policy);
    assert!(!skipped.needs_update);
    assert_eq!(
        skipped.reason,
        crate::models::UpdateCheckReason::AutoUpdateDisabled
    );

    let mut pinned = base.clone();
    let policy = crate::models::ClientAutoUpdatePolicy {
        pinned_version: Some("4.1".to_string()),
        ..Default::default()
    };
    apply_client_update_policy(&mut pinned, &policy);
    assert!(!pinned.needs_update);

    let mut notify_only = base.clone();
    let policy = crate::models::ClientAutoUpdatePolicy {
        install: crate::models::UpdateInstallPolicy::NotifyOnly,
        ..Default::default()
    };
    apply_client_update_policy(&mut notify_only, &policy);
    assert!(notify_only.needs_update);
    assert_eq!(notify_only.action, crate::models::UpdateAction::None);

    let mut automatic = base;
    let default_policy = crate::models::ClientAutoUpdatePolicy::default();
    apply_client_update_policy(&mut automatic, &default_policy);
    assert_eq!(automatic.action, crate::models::UpdateAction::Download);
}

#[test]
fn update_client_update_policy_persists_and_validates() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let client_dir = make_client_dir(dir.path(), "PolicyClient");
    let saved = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, None)
        .expect("保存客户端");
    let policy = crate::models::ClientAutoUpdatePolicy {
        check: crate::models::UpdateCheckPolicy::Manual,
        download: crate::models::UpdateDownloadPolicy::Ask,
        install: crate::models::UpdateInstallPolicy::NotifyOnly,
        skipped_version: Some(" 1.2 ".to_string()),
        pinned_version: None,
    };
    let updated = backend
        .update_client_update_policy(&saved.id, policy.clone())
        .expect("保存更新策略");
    assert_eq!(
        updated.auto_update_policy.skipped_version.as_deref(),
        Some("1.2")
    );
    assert_eq!(updated.auto_update_policy.check, policy.check);
    let reloaded = backend
        .registry
        .client_installation_by_id(&saved.id)
        .expect("读取")
        .expect("存在");
    assert_eq!(reloaded.auto_update_policy.download, policy.download);
    let invalid = crate::models::ClientAutoUpdatePolicy {
        skipped_version: Some("1".to_string()),
        pinned_version: Some("2".to_string()),
        ..Default::default()
    };
    assert!(backend
        .update_client_update_policy(&saved.id, invalid)
        .is_err());
}

#[test]
fn update_client_launch_options_persists_and_validates() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let client_dir = make_client_dir(dir.path(), "LaunchOptionsClient");
    let saved = backend
        .upsert_client_installation(client_dir.to_str().expect("路径"), false, None)
        .expect("保存客户端");
    let script = dir.path().join("session.cfg");
    std::fs::write(&script, b"player_name \"Temp\"\n").expect("写入脚本");
    let options = crate::models::LaunchOptions {
        arguments: vec!["connect".to_string(), "127.0.0.1:8303".to_string()],
        environment: vec![crate::models::LaunchEnvVar {
            key: "DDNET_TEST".to_string(),
            value: "1".to_string(),
        }],
        working_dir: None,
        session_config_script: Some(script.to_string_lossy().to_string()),
        restore_snapshot_after_exit: false,
    };
    let updated = backend
        .update_client_launch_options(&saved.id, options.clone())
        .expect("保存启动设置");
    assert_eq!(updated.launch_options, options);

    let reloaded = backend
        .registry
        .client_installation_by_id(&saved.id)
        .expect("读取记录")
        .expect("记录存在");
    assert_eq!(reloaded.launch_options, options);

    let invalid = crate::models::LaunchOptions {
        arguments: vec!["-f".to_string()],
        ..Default::default()
    };
    assert!(backend
        .update_client_launch_options(&saved.id, invalid)
        .is_err());
}
