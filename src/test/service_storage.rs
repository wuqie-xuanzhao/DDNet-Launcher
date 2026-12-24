use crate::models::{AppSettings, DownloadJob, DownloadJobStatus};
use crate::onboarding::{LauncherState, OnboardingStep};
use crate::paths;
use crate::registry::NewPlaySession;
use crate::service::Backend;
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
