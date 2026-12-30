use crate::models::{AppSettings, DownloadJob, DownloadJobStatus};
use crate::onboarding::{LauncherState, OnboardingStep};
use crate::paths;
use crate::registry::NewPlaySession;
use crate::service::{Backend, StorageCategory, StorageCategoryKind, StorageOverview};
use std::path::Path;

fn state_path(data_root: &Path) -> std::path::PathBuf {
    data_root.join(paths::LAUNCHER_STATE_FILE_NAME)
}

fn write_state(data_root: &Path, name: &str) {
    let mut state = LauncherState {
        onboarding_step: OnboardingStep::Completed,
        player_name: name.to_string(),
        ..LauncherState::default()
    };
    state
        .save(&state_path(data_root))
        .expect("状态文件应写入成功");
}

fn active_download_job() -> DownloadJob {
    DownloadJob {
        id: "job-active".to_string(),
        client_installation_id: "client-1".to_string(),
        client_id: "ddnet".to_string(),
        channel: "stable".to_string(),
        version: "19.0".to_string(),
        asset_url: "https://example.com/ddnet.zip".to_string(),
        sha256: "0".repeat(64),
        size: 1,
        status: DownloadJobStatus::Downloading,
        downloaded_bytes: 0,
        cache_path: String::new(),
        error: None,
    }
}

#[test]
fn backup_round_trip_includes_config_profiles_directory() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let credential = data_root.join(
        "config_profiles/qmclient/profiles/p1/files/qmclient/config/credentials/title_token.txt",
    );
    std::fs::create_dir_all(credential.parent().expect("凭据父目录")).expect("创建目录");
    std::fs::write(&credential, b"backup-token").expect("写入凭据");
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("备份条目")
        .id
        .clone();
    let backed_up = backup_dir.join(&backup_id).join(
        "config_profiles/qmclient/profiles/p1/files/qmclient/config/credentials/title_token.txt",
    );
    assert_eq!(
        std::fs::read(&backed_up).expect("读取备份凭据"),
        b"backup-token"
    );

    std::fs::write(&credential, b"changed-token").expect("修改凭据");
    backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect("恢复备份");
    assert_eq!(
        std::fs::read(&credential).expect("读取恢复凭据"),
        b"backup-token"
    );
}

#[test]
fn backup_round_trip_restores_database_and_launcher_state() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let mut settings: AppSettings = backend.load_settings().expect("读取设置");
    settings.close_panel_after_launch = false;
    settings.auto_check_updates = true;
    settings.extra_trusted_hosts = vec!["backup.example.com".to_string()];
    backend
        .registry
        .save_app_settings(&settings)
        .expect("写入设置");
    write_state(&data_root, "备份玩家");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    assert!(!created.data_restored);
    assert_eq!(created.overview.backup_count, 1);
    let entry = created.overview.backups.first().expect("应有备份条目");
    assert!(entry.has_launcher_state);
    assert!(entry.size_bytes > 0);
    assert!(created.overview.database_bytes > 0);
    let backup_id = entry.id.clone();

    let mut changed = backend.load_settings().expect("读取设置");
    changed.close_panel_after_launch = true;
    changed.auto_check_updates = false;
    changed.extra_trusted_hosts = vec!["changed.example.com".to_string()];
    backend
        .registry
        .save_app_settings(&changed)
        .expect("修改设置");
    write_state(&data_root, "修改后");

    let restored = backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect("恢复备份");
    assert!(restored.data_restored);
    assert!(
        restored.warnings.is_empty(),
        "警告：{:?}",
        restored.warnings
    );
    let restored_state = restored.restored_launcher_state.expect("应返回启动器状态");
    assert_eq!(restored_state.player_name, "备份玩家");

    let restored_settings = backend.load_settings().expect("读取恢复后的设置");
    assert!(!restored_settings.close_panel_after_launch);
    assert!(restored_settings.auto_check_updates);
    assert_eq!(
        restored_settings.extra_trusted_hosts,
        vec!["backup.example.com".to_string()]
    );
    assert_eq!(
        LauncherState::load(&state_path(&data_root)).player_name,
        "备份玩家"
    );

    let deleted = backend
        .delete_backup(&backup_dir_text, &backup_id)
        .expect("删除备份");
    assert_eq!(deleted.overview.backup_count, 0);
    assert!(!backup_dir.join(&backup_id).exists());
}

#[test]
fn backup_without_launcher_state_keeps_current_state_file() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let entry = created.overview.backups.first().expect("应有备份条目");
    assert!(!entry.has_launcher_state);
    let backup_id = entry.id.clone();

    write_state(&data_root, "备份后写入");
    let restored = backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect("恢复备份");
    assert!(restored.restored_launcher_state.is_none());
    assert_eq!(
        LauncherState::load(&state_path(&data_root)).player_name,
        "备份后写入"
    );
}

#[test]
fn backup_rejects_relative_dir_and_invalid_ids() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    assert!(backend.create_backup("relative/backups").is_err());
    assert!(backend
        .delete_backup(&backup_dir_text, "../outside")
        .is_err());
    assert!(backend.restore_backup(&backup_dir_text, "missing").is_err());
}

#[test]
fn restore_rejects_corrupt_or_incompatible_backup_without_touching_current_data() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("应有备份条目")
        .id
        .clone();

    let mut changed: AppSettings = backend.load_settings().expect("读取设置");
    changed.extra_trusted_hosts = vec!["keep.example.com".to_string()];
    backend
        .registry
        .save_app_settings(&changed)
        .expect("写入当前设置");

    // 破坏备份数据库结构，恢复必须整体失败且当前数据保持不变。
    let backup_db = backup_dir.join(&backup_id).join(paths::DATABASE_FILE_NAME);
    let conn = rusqlite::Connection::open(&backup_db).expect("打开备份数据库");
    conn.execute_batch("DROP TABLE client_fingerprints;")
        .expect("破坏备份表结构");
    drop(conn);
    assert!(backend
        .restore_backup(&backup_dir_text, &backup_id)
        .is_err());
    assert_eq!(
        backend
            .load_settings()
            .expect("读取当前设置")
            .extra_trusted_hosts,
        vec!["keep.example.com".to_string()]
    );

    // 损坏的备份数据库应被完整性检查拒绝。
    let fake_dir = backup_dir.join("20260101-000000");
    std::fs::create_dir_all(&fake_dir).expect("创建假备份目录");
    std::fs::write(
        fake_dir.join("backup.json"),
        r#"{"schema_version":1,"created_at":"2026-01-01T00:00:00Z","has_launcher_state":false}"#,
    )
    .expect("写入假元数据");
    std::fs::write(
        fake_dir.join(paths::DATABASE_FILE_NAME),
        b"not a sqlite database",
    )
    .expect("写入损坏数据库");
    assert!(backend
        .restore_backup(&backup_dir_text, "20260101-000000")
        .is_err());
}

#[test]
fn restore_and_cache_cleanup_are_rejected_while_download_is_active() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("应有备份条目")
        .id
        .clone();
    backend
        .manager
        .insert(active_download_job())
        .expect("插入活动下载任务");

    let restore_error = backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect_err("活动下载时应拒绝恢复");
    assert!(restore_error.to_string().contains("下载或安装任务"));
    let cache_error = backend
        .clear_expired_cache(&backup_dir_text)
        .expect_err("活动下载时应拒绝清理缓存");
    assert!(cache_error.to_string().contains("下载或安装任务"));
}

#[test]
fn restore_settles_open_play_sessions_from_backup() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let exe_path = dir.path().join("NotRunningClient.exe");
    backend
        .registry
        .start_play_session(NewPlaySession {
            client_installation_id: None,
            client_name: "DDNet",
            client_id: "ddnet",
            version: None,
            executable_path: exe_path.to_string_lossy().as_ref(),
            started_at: now - 120,
            last_seen_at: now - 60,
        })
        .expect("写入打开中的游玩会话");
    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("应有备份条目")
        .id
        .clone();

    let restored = backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect("恢复备份");
    assert!(restored.data_restored);
    let sessions = backend.registry.list_play_sessions().expect("读取会话");
    assert_eq!(sessions.len(), 1);
    assert!(
        sessions[0].ended_at.is_some(),
        "恢复后残留的打开中会话应被结算，而不是继续计时"
    );
    assert!(
        backend
            .playtime_history()
            .expect("读取游玩历史")
            .active
            .is_none(),
        "恢复后不应把旧会话显示为正在游玩"
    );
}

#[test]
fn restore_rejected_while_running_client_has_open_session() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("应有备份条目")
        .id
        .clone();

    let current_exe = std::env::current_exe().expect("当前测试进程路径");
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    backend
        .registry
        .start_play_session(NewPlaySession {
            client_installation_id: None,
            client_name: "DDNet",
            client_id: "ddnet",
            version: None,
            executable_path: current_exe.to_string_lossy().as_ref(),
            started_at: now,
            last_seen_at: now,
        })
        .expect("写入运行中会话");

    let error = backend
        .restore_backup(&backup_dir_text, &backup_id)
        .expect_err("客户端运行中应拒绝恢复");
    assert!(error.to_string().contains("客户端正在运行"));
}

#[test]
fn empty_backup_dir_uses_data_root_backups_and_cleanup_reports_zero() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");
    std::fs::create_dir_all(cache_dir.join("downloads")).expect("创建下载缓存目录");

    let overview = backend.storage_overview("").expect("读取默认备份概览");
    assert_eq!(
        overview.backup_dir,
        paths::normalize_path_text(&data_root.join(paths::BACKUP_DIR_NAME))
    );

    let created = backend.create_backup("").expect("使用默认目录创建备份");
    assert_eq!(created.overview.backup_count, 1);
    assert!(data_root.join(paths::BACKUP_DIR_NAME).exists());

    let cleared = backend.clear_expired_cache("").expect("清理过期缓存");
    let message = cleared.message.expect("应返回提示");
    assert!(message.contains("没有") || message.contains("已清理"));
}

fn category(overview: &StorageOverview, kind: StorageCategoryKind) -> &StorageCategory {
    overview
        .analysis
        .categories
        .iter()
        .find(|category| category.kind == kind)
        .expect("应包含存储分析分类")
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("创建测试目录");
    }
    std::fs::write(path, bytes).expect("写入测试文件");
}

#[test]
fn storage_analysis_splits_owned_data_without_double_counting() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = data_root.join("cache");
    let backup_dir = data_root.join("custom-backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");
    write_state(&data_root, "存储分析");
    write_bytes(
        &data_root.join("config_profiles/ddnet/player.cfg"),
        &[7u8; 100],
    );
    write_bytes(
        &data_root.join("instances/ddnet/19.0/DDNet.exe"),
        &[1u8; 2000],
    );
    write_bytes(
        &data_root.join("instances/ddnet/19.0/data/maps/a.map"),
        &[2u8; 500],
    );
    write_bytes(&data_root.join("clients/ddnet/DDNet.exe"), &[3u8; 1000]);
    write_bytes(&cache_dir.join("downloads/pkg.zip"), &[4u8; 4096]);
    write_bytes(&cache_dir.join("manifests/index.json"), &[5u8; 128]);
    write_bytes(&cache_dir.join("unknown.bin"), &[6u8; 64]);
    write_bytes(&data_root.join("notes/readme.txt"), &[8u8; 40]);
    write_bytes(&data_root.join("other_note.txt"), &[9u8; 30]);
    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_entry = created.overview.backups.first().expect("应有备份").clone();

    let overview = backend
        .storage_overview(&backup_dir_text)
        .expect("读取存储分析");
    assert_cache_and_clients_breakdown(&overview);
    assert_remaining_categories_and_totals(&overview, &backup_entry);
}

fn assert_cache_and_clients_breakdown(overview: &StorageOverview) {
    let cache = category(overview, StorageCategoryKind::Cache);
    assert_eq!(cache.size_bytes, 4096 + 128 + 64);
    assert_eq!(cache.file_count, 3);
    assert!(cache
        .items
        .iter()
        .any(|item| item.name == "downloads" && item.size_bytes == 4096));
    assert!(cache.items.iter().any(|item| item.name == "manifests"));
    assert!(cache.items.iter().any(|item| item.name == "unknown.bin"));

    let clients = category(overview, StorageCategoryKind::ManagedClients);
    assert_eq!(clients.size_bytes, 3500);
    assert_eq!(clients.file_count, 3);
    assert!(clients
        .items
        .iter()
        .any(|item| item.name == "clients/ddnet" && item.size_bytes == 1000));
    assert!(clients
        .items
        .iter()
        .any(|item| item.name == "instances/ddnet/19.0" && item.size_bytes == 2500));
}

fn assert_remaining_categories_and_totals(
    overview: &StorageOverview,
    backup_entry: &crate::service::BackupEntry,
) {
    let analysis = &overview.analysis;
    let config = category(overview, StorageCategoryKind::ConfigProfiles);
    assert_eq!(config.size_bytes, 100);
    assert_eq!(config.file_count, 1);
    assert_eq!(config.items.len(), 1);
    assert_eq!(config.items[0].name, "ddnet");
    assert!(config.items[0].is_dir);

    let database = category(overview, StorageCategoryKind::Database);
    assert_eq!(database.size_bytes, overview.database_bytes);
    assert!(database.size_bytes > 0);
    assert!(!database.items.is_empty());

    let state = category(overview, StorageCategoryKind::LauncherState);
    assert_eq!(state.size_bytes, overview.state_bytes);
    assert_eq!(state.file_count, 1);
    assert_eq!(state.items[0].name, paths::LAUNCHER_STATE_FILE_NAME);

    let backups = category(overview, StorageCategoryKind::Backups);
    assert_eq!(backups.size_bytes, overview.backup_bytes);
    assert_eq!(backups.size_bytes, backup_entry.size_bytes);
    assert_eq!(backups.file_count, backup_entry.file_count);
    assert_eq!(backups.items.len(), 1);
    assert_eq!(backups.items[0].name, backup_entry.id);

    let other = category(overview, StorageCategoryKind::Other);
    assert_eq!(other.size_bytes, 70);
    assert_eq!(other.file_count, 2);
    assert!(other.items.iter().any(|item| item.name == "notes"));
    assert!(other.items.iter().any(|item| item.name == "other_note.txt"));
    assert!(!other.items.iter().any(|item| item.name == "custom-backups"));
    assert!(!other.items.iter().any(|item| item.name == "cache"));

    let expected_total = analysis
        .categories
        .iter()
        .map(|category| category.size_bytes)
        .sum::<u64>();
    assert_eq!(analysis.total_bytes, expected_total);
    assert_eq!(analysis.categories.len(), 7);
    assert_eq!(
        analysis.file_count,
        analysis
            .categories
            .iter()
            .map(|category| category.file_count)
            .sum::<usize>()
    );
    assert!(!analysis.scanned_at.is_empty());
}

#[test]
fn verify_backups_reports_empty_valid_and_corrupt_backups() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let cache_dir = dir.path().join("cache");
    let backup_dir = dir.path().join("backups");
    let backup_dir_text = backup_dir.to_string_lossy().to_string();
    let backend = Backend::open(&data_root, &cache_dir).expect("打开后端");

    let empty = backend
        .verify_backups(&backup_dir_text)
        .expect("空备份仓库校验");
    assert!(empty.warnings.is_empty());
    assert!(empty.message.expect("应返回提示").contains("没有"));
    assert!(!backup_dir.exists(), "校验不应创建备份目录");

    write_state(&data_root, "校验备份");
    let created = backend.create_backup(&backup_dir_text).expect("创建备份");
    let backup_id = created
        .overview
        .backups
        .first()
        .expect("应有备份")
        .id
        .clone();
    let valid = backend
        .verify_backups(&backup_dir_text)
        .expect("校验有效备份");
    assert!(valid.warnings.is_empty());
    assert!(valid.message.expect("应返回提示").contains("全部可用"));

    // 元数据标记含启动器配置但配置文件缺失时应校验失败，恢复文件后继续测试数据库结构。
    let backup_path = backup_dir.join(&backup_id);
    let backup_state = backup_path.join(paths::LAUNCHER_STATE_FILE_NAME);
    let state_bytes = std::fs::read(&backup_state).expect("读取备份状态");
    std::fs::remove_file(&backup_state).expect("移除备份状态");
    assert!(backend.verify_backups(&backup_dir_text).is_err());
    std::fs::write(&backup_state, state_bytes).expect("恢复备份状态");
    // 备份数据库结构不兼容时空数据库完整，但校验必须失败。
    let backup_db = backup_path.join(paths::DATABASE_FILE_NAME);
    let conn = rusqlite::Connection::open(&backup_db).expect("打开备份数据库");
    conn.execute_batch(
        "ALTER TABLE client_fingerprints RENAME TO client_fingerprints_old;
         CREATE TABLE client_fingerprints (client_id TEXT NOT NULL);",
    )
    .expect("破坏备份表结构");
    drop(conn);
    let incompatible = backend
        .verify_backups(&backup_dir_text)
        .expect_err("结构不兼容应返回校验失败");
    assert!(incompatible.to_string().contains("不兼容"));
    // 空 SQLite 数据库缺少核心表，同样应被结构校验拒绝。
    std::fs::remove_file(&backup_db).expect("移除备份数据库");
    drop(rusqlite::Connection::open(&backup_db).expect("创建空备份数据库"));
    let empty_db = backend
        .verify_backups(&backup_dir_text)
        .expect_err("空数据库应返回校验失败");
    assert!(empty_db.to_string().contains(&backup_id));

    write_bytes(&backup_db, b"broken sqlite");
    let corrupt = backend
        .verify_backups(&backup_dir_text)
        .expect_err("损坏备份应返回校验失败");
    let corrupt_text = corrupt.to_string();
    assert!(corrupt_text.contains(&backup_id));
    assert!(corrupt_text.contains("校验失败"));

    let malformed_id = "20260101-000000";
    write_bytes(
        &backup_dir.join(malformed_id).join("backup.json"),
        b"not json",
    );
    let malformed = backend
        .verify_backups(&backup_dir_text)
        .expect_err("损坏元数据应返回校验失败");
    assert!(malformed.to_string().contains(malformed_id));
}

#[test]
fn backup_candidates_ignore_live_data_under_backup_parent() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("live-data");
    let backend = Backend::open(&data_root, &dir.path().join("cache")).expect("打开后端");
    let parent_text = dir.path().to_string_lossy().to_string();
    let result = backend.verify_backups(&parent_text);
    let empty = result.expect("实时数据目录不应被当作备份");
    assert!(empty.message.expect("应返回提示").contains("没有"));
    let timestamp = dir.path().join("20260101-000000");
    write_bytes(&timestamp.join(paths::DATABASE_FILE_NAME), b"broken");
    let result = backend.verify_backups(&parent_text);
    let error = result.expect_err("时间戳备份目录应被校验");
    assert!(error.to_string().contains("20260101-000000"));
}

#[test]
fn cache_dir_inside_builtin_root_is_owned_by_builtin_category() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let backend = Backend::open(&data_root, &data_root.join("clients")).expect("打开后端");
    write_bytes(&data_root.join("clients/ddnet/DDNet.exe"), &[1u8; 1200]);
    let overview = backend.storage_overview("").expect("读取存储分析");
    let cache = category(&overview, StorageCategoryKind::Cache);
    assert_eq!(cache.size_bytes, 0);
    assert_eq!(cache.file_count, 0);
    assert!(cache.items.is_empty());
    let clients = category(&overview, StorageCategoryKind::ManagedClients);
    assert_eq!((clients.size_bytes, clients.file_count), (1200, 1));
    let other = category(&overview, StorageCategoryKind::Other);
    assert!(!other.items.iter().any(|item| item.name == "clients"));
    let analysis = &overview.analysis;
    let total: u64 = analysis.categories.iter().map(|c| c.size_bytes).sum();
    assert_eq!(analysis.total_bytes, total);
}
