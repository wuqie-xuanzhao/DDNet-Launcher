use super::*;
use crate::models::playtime::PlaySessionRecord;
use crate::registry::{ClientRegistry, NewPlaySession};
use time::{Date, Month, UtcOffset};

fn utc_epoch(year: i32, month: u8, day: u8, seconds_of_day: i64) -> i64 {
    let date = Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap();
    date.midnight().assume_utc().unix_timestamp() + seconds_of_day
}

fn session_record(id: i64, started_at: i64, ended_at: Option<i64>) -> PlaySessionRecord {
    PlaySessionRecord {
        id,
        client_installation_id: Some("client-main".to_string()),
        client_name: "QmClient".to_string(),
        client_id: "qmclient".to_string(),
        version: Some("2.62.4".to_string()),
        executable_path: "C:/Games/QmClient/DDNet.exe".to_string(),
        started_at,
        ended_at,
        last_seen_at: ended_at.unwrap_or(started_at),
    }
}

#[test]
fn aggregate_splits_session_across_local_midnight() {
    let start = utc_epoch(2026, 12, 23, 23 * 3600 + 30 * 60);
    let end = utc_epoch(2026, 12, 24, 30 * 60);
    let sessions = vec![session_record(1, start, Some(end))];

    let history = aggregate_playtime_history_with_offset(&sessions, end, &|_| UtcOffset::UTC);

    assert_eq!(history.today, "2026-12-24");
    assert_eq!(history.days.len(), 2);
    assert_eq!(history.days[0].date, "2026-12-23");
    assert_eq!(history.days[0].total_seconds, 1800);
    assert_eq!(history.days[0].session_count, 1);
    assert_eq!(history.days[1].date, "2026-12-24");
    assert_eq!(history.days[1].total_seconds, 1800);
    assert_eq!(history.days[1].session_count, 1);
    assert_eq!(history.days[0].clients[0].last_played_at, Some(end));
    assert_eq!(history.days[1].clients[0].last_played_at, Some(end));
    assert!(history.active.is_none());
}

#[test]
fn aggregate_uses_local_offset_for_day_boundary() {
    let start = utc_epoch(2026, 12, 24, 3600);
    let end = utc_epoch(2026, 12, 24, 2 * 3600);
    let sessions = vec![session_record(1, start, Some(end))];

    let east = UtcOffset::from_hms(8, 0, 0).unwrap();
    let east_history = aggregate_playtime_history_with_offset(&sessions, end, &|_| east);
    assert_eq!(east_history.days.len(), 1);
    assert_eq!(east_history.days[0].date, "2026-12-24");

    let west = UtcOffset::from_hms(-5, 0, 0).unwrap();
    let west_history = aggregate_playtime_history_with_offset(&sessions, end, &|_| west);
    assert_eq!(west_history.days.len(), 1);
    assert_eq!(west_history.days[0].date, "2026-12-23");
}

#[test]
fn aggregate_includes_running_session_until_now() {
    let now = utc_epoch(2026, 12, 24, 12 * 3600);
    let start = now - 2 * 3600;
    let mut running = session_record(1, start, None);
    running.last_seen_at = now - 300;
    let sessions = vec![running];

    let history = aggregate_playtime_history_with_offset(&sessions, now, &|_| UtcOffset::UTC);

    assert_eq!(history.days.len(), 1);
    assert_eq!(history.days[0].date, "2026-12-24");
    assert_eq!(history.days[0].total_seconds, 7200);
    assert_eq!(history.days[0].clients[0].last_played_at, Some(now));
    let active = history.active.expect("进行中会话应被标记为 active");
    assert_eq!(active.client_name, "QmClient");
    assert_eq!(active.client_id, "qmclient");
    assert_eq!(
        active.client_installation_id.as_deref(),
        Some("client-main")
    );
    assert_eq!(active.started_at, start);
    assert_eq!(active.elapsed_seconds, 7200);
}

#[test]
fn aggregate_merges_clients_and_sorts_by_duration() {
    let start = utc_epoch(2026, 12, 24, 10 * 3600);
    let mut first = session_record(1, start, Some(start + 900));
    first.client_name = "DDNet".to_string();
    first.client_id = "ddnet".to_string();
    first.version = None;
    let second = session_record(2, start + 1000, Some(start + 4600));
    let sessions = vec![first, second];

    let history =
        aggregate_playtime_history_with_offset(&sessions, start + 5000, &|_| UtcOffset::UTC);

    assert_eq!(history.days.len(), 1);
    let day = &history.days[0];
    assert_eq!(day.total_seconds, 4500);
    assert_eq!(day.session_count, 2);
    assert_eq!(day.clients.len(), 2);
    assert_eq!(day.clients[0].client_name, "QmClient");
    assert_eq!(day.clients[0].total_seconds, 3600);
    assert_eq!(day.clients[0].last_played_at, Some(start + 4600));
    assert_eq!(day.clients[1].client_name, "DDNet");
    assert_eq!(day.clients[1].total_seconds, 900);
    assert_eq!(day.clients[1].last_played_at, Some(start + 900));
}

#[test]
fn aggregate_keeps_installations_with_same_client_id_separate() {
    let start = utc_epoch(2026, 12, 24, 10 * 3600);
    let mut first = session_record(1, start, Some(start + 3600));
    first.client_installation_id = Some("client-a".to_string());
    let mut second = session_record(2, start + 4000, Some(start + 5800));
    second.client_installation_id = Some("client-b".to_string());
    let sessions = vec![first, second];

    let history =
        aggregate_playtime_history_with_offset(&sessions, start + 6000, &|_| UtcOffset::UTC);

    let day = &history.days[0];
    assert_eq!(day.clients.len(), 2);
    let client_a = day
        .clients
        .iter()
        .find(|entry| entry.client_installation_id.as_deref() == Some("client-a"))
        .expect("应保留 client-a");
    assert_eq!(client_a.total_seconds, 3600);
    assert_eq!(client_a.last_played_at, Some(start + 3600));
    let client_b = day
        .clients
        .iter()
        .find(|entry| entry.client_installation_id.as_deref() == Some("client-b"))
        .expect("应保留 client-b");
    assert_eq!(client_b.total_seconds, 1800);
    assert_eq!(client_b.last_played_at, Some(start + 5800));
}

#[test]
fn aggregate_splits_at_dst_local_midnight() {
    let dst_offset = |timestamp: i64| {
        let transition = utc_epoch(2026, 3, 8, 7 * 3600);
        if timestamp >= transition {
            UtcOffset::from_hms(-4, 0, 0).unwrap()
        } else {
            UtcOffset::from_hms(-5, 0, 0).unwrap()
        }
    };
    let start = utc_epoch(2026, 3, 8, 5 * 3600 + 30 * 60);
    let end = utc_epoch(2026, 3, 9, 4 * 3600 + 30 * 60);
    let sessions = vec![session_record(1, start, Some(end))];

    let history = aggregate_playtime_history_with_offset(&sessions, end, &dst_offset);

    assert_eq!(history.today, "2026-03-09");
    assert_eq!(history.days.len(), 2);
    assert_eq!(history.days[0].date, "2026-03-08");
    assert_eq!(history.days[0].total_seconds, 22 * 3600 + 30 * 60);
    assert_eq!(history.days[1].date, "2026-03-09");
    assert_eq!(history.days[1].total_seconds, 30 * 60);
}

#[test]
fn registry_tracks_open_heartbeat_and_finish() {
    let dir = tempfile::tempdir().expect("临时目录");
    let registry = ClientRegistry::open(&dir.path().join("launcher.sqlite")).expect("打开注册表");
    let id = registry
        .start_play_session(NewPlaySession {
            client_installation_id: Some("client-main"),
            client_name: "QmClient",
            client_id: "qmclient",
            version: Some("2.62.4"),
            executable_path: "C:/Games/QmClient/DDNet.exe",
            started_at: 1000,
            last_seen_at: 1000,
        })
        .expect("开始会话")
        .expect("首次会话应创建");

    registry.heartbeat_play_session(id, 1200).expect("心跳更新");
    registry
        .heartbeat_play_session(id, 1100)
        .expect("旧心跳不应回退");
    let open = registry.list_open_play_sessions().expect("读取进行中会话");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, id);
    assert_eq!(open[0].last_seen_at, 1200);

    registry.finish_play_session(id, 1300).expect("结束会话");
    assert!(registry
        .list_open_play_sessions()
        .expect("读取进行中会话")
        .is_empty());
    let all = registry.list_play_sessions().expect("读取全部会话");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].ended_at, Some(1300));
}

#[test]
fn registry_blocks_overlapping_path_and_clamps_clock_rollback() {
    let dir = tempfile::tempdir().expect("临时目录");
    let registry = ClientRegistry::open(&dir.path().join("launcher.sqlite")).expect("打开注册表");
    let id = registry
        .start_play_session(NewPlaySession {
            client_installation_id: Some("client-main"),
            client_name: "QmClient",
            client_id: "qmclient",
            version: Some("2.62.4"),
            executable_path: "C:/Games/QmClient/DDNet.exe",
            started_at: 1000,
            last_seen_at: 1000,
        })
        .expect("开始会话")
        .expect("首次会话应创建");
    let duplicate = registry
        .start_play_session(NewPlaySession {
            client_installation_id: None,
            client_name: "QmClient Copy",
            client_id: "qmclient",
            version: None,
            executable_path: "c:/games/qmclient/ddnet.exe",
            started_at: 1050,
            last_seen_at: 1050,
        })
        .expect("重复路径查询不应失败");
    assert!(duplicate.is_none(), "同路径已有进行中会话时不应重复创建");

    registry.heartbeat_play_session(id, 1500).expect("心跳更新");
    registry.finish_play_session(id, 1200).expect("结束会话");
    let all = registry.list_play_sessions().expect("读取全部会话");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].ended_at, Some(1500));
    assert_eq!(all[0].last_seen_at, 1500);

    let next = registry
        .start_play_session(NewPlaySession {
            client_installation_id: None,
            client_name: "QmClient",
            client_id: "qmclient",
            version: None,
            executable_path: "C:/Games/QmClient/DDNet.exe",
            started_at: 1600,
            last_seen_at: 1600,
        })
        .expect("开始新一轮会话")
        .expect("上一会话结束后应允许重新创建");
    assert_ne!(next, id);
}

#[test]
fn backend_settles_stale_session_on_startup() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("打开后端");
    let id = backend
        .registry
        .start_play_session(NewPlaySession {
            client_installation_id: None,
            client_name: "TestClient",
            client_id: "unknown",
            version: None,
            executable_path: "C:/definitely-missing/DDNet.exe",
            started_at: 1000,
            last_seen_at: 1600,
        })
        .expect("写入未结束会话")
        .expect("应创建未结束会话");

    backend.settle_open_play_sessions();

    assert!(backend
        .registry
        .list_open_play_sessions()
        .expect("读取进行中会话")
        .is_empty());
    let all = backend.registry.list_play_sessions().expect("读取全部会话");
    let record = all
        .iter()
        .find(|session| session.id == id)
        .expect("会话应仍存在");
    assert_eq!(record.ended_at, Some(1600));
}
