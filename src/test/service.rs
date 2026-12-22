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
