//! 游玩时长计时：会话生命周期、启动后恢复与历史聚合。

use crate::error::ManagerError;
use crate::models::playtime::{
    ActivePlaySession, PlaySessionRecord, PlaytimeClientTotal, PlaytimeDay, PlaytimeHistory,
};
use crate::models::ClientInstallation;
use crate::registry::{ClientRegistry, NewPlaySession};
use crate::service::events::AppEvent;
use crate::service::Backend;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use time::{Date, OffsetDateTime, UtcOffset};

/// 启动探测最长轮询次数。
const MONITOR_STARTUP_MAX_POLLS: usize = 60;
/// 启动探测轮询间隔（毫秒）。
const MONITOR_STARTUP_POLL_INTERVAL_MS: u64 = 250;

/// 启动游玩会话时记录的客户端身份信息。
#[derive(Clone, Debug)]
pub(crate) struct PlayClientInfo {
    /// 对应客户端安装记录 ID。
    pub installation_id: Option<String>,
    /// 客户端展示名称。
    pub display_name: String,
    /// 客户端类型标识。
    pub client_id: String,
    /// 客户端版本号。
    pub version: Option<String>,
}

impl PlayClientInfo {
    /// 由已登记的客户端安装记录构造身份信息。
    pub(crate) fn from_client(client: &ClientInstallation) -> Self {
        Self {
            installation_id: Some(client.id.clone()),
            display_name: client.display_name.clone(),
            client_id: client.client_id.clone(),
            version: client.version.clone(),
        }
    }

    /// 由未知客户端可执行文件路径构造兜底身份信息。
    pub(crate) fn from_unknown_path(path: &str) -> Self {
        let display_name = Path::new(path)
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("DDNet")
            .to_string();
        Self {
            installation_id: None,
            display_name,
            client_id: "unknown".to_string(),
            version: None,
        }
    }
}

/// 当前 Unix 时间戳（秒）。
pub(crate) fn current_unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 读取注册表中的全部游玩会话并聚合为首页历史数据。
pub(crate) fn playtime_history_from_registry(
    registry: &ClientRegistry,
    now_epoch: i64,
) -> Result<PlaytimeHistory, ManagerError> {
    let sessions = registry.list_play_sessions()?;
    Ok(playtime_history_from_sessions(&sessions, now_epoch))
}

/// 用同一份会话快照聚合首页历史视图，供导出与快照刷新共用。
pub(crate) fn playtime_history_from_sessions(
    sessions: &[PlaySessionRecord],
    now_epoch: i64,
) -> PlaytimeHistory {
    aggregate_playtime_history_with_offset(sessions, now_epoch, &local_offset_at)
}

/// 以可注入的时区函数聚合会话，便于测试跨日与跨时区场景。
pub(crate) fn aggregate_playtime_history_with_offset(
    sessions: &[PlaySessionRecord],
    now_epoch: i64,
    offset_at: &dyn Fn(i64) -> UtcOffset,
) -> PlaytimeHistory {
    let mut days: BTreeMap<String, DayAccumulator> = BTreeMap::new();
    for session in sessions {
        let end = match session.ended_at {
            Some(ended_at) => ended_at.max(session.started_at),
            None => now_epoch.max(session.started_at),
        };
        add_play_interval(&mut days, session, (session.started_at, end), offset_at);
    }

    let active = sessions
        .iter()
        .filter(|session| session.ended_at.is_none())
        .max_by_key(|session| session.started_at)
        .map(|session| ActivePlaySession {
            client_installation_id: session.client_installation_id.clone(),
            client_id: session.client_id.clone(),
            client_name: session.client_name.clone(),
            started_at: session.started_at,
            elapsed_seconds: now_epoch.saturating_sub(session.started_at).max(0) as u64,
        });

    let today_date = OffsetDateTime::from_unix_timestamp(now_epoch)
        .ok()
        .map(|datetime| datetime.to_offset(offset_at(now_epoch)).date())
        .unwrap_or(Date::MIN);
    let today = date_key(today_date);
    let days = days
        .into_iter()
        .map(|(date, accumulator)| {
            let mut clients: Vec<PlaytimeClientTotal> = accumulator
                .clients
                .into_iter()
                .map(
                    |((client_installation_id, client_id, version, client_name), totals)| {
                        PlaytimeClientTotal {
                            client_installation_id,
                            client_name,
                            client_id,
                            version,
                            total_seconds: totals.seconds,
                            session_count: totals.sessions,
                            last_played_at: totals.last_played_at,
                        }
                    },
                )
                .collect();
            clients.sort_by(|left, right| {
                right
                    .total_seconds
                    .cmp(&left.total_seconds)
                    .then_with(|| left.client_name.cmp(&right.client_name))
            });
            PlaytimeDay {
                date,
                total_seconds: accumulator.total_seconds,
                session_count: accumulator.session_count,
                clients,
            }
        })
        .collect();

    PlaytimeHistory {
        today,
        days,
        active,
    }
}

#[derive(Default)]
struct DayAccumulator {
    total_seconds: u64,
    session_count: u32,
    clients: BTreeMap<(Option<String>, String, Option<String>, String), ClientAccumulator>,
}

#[derive(Default)]
struct ClientAccumulator {
    seconds: u64,
    sessions: u32,
    last_played_at: Option<i64>,
}

fn add_play_interval(
    days: &mut BTreeMap<String, DayAccumulator>,
    session: &PlaySessionRecord,
    interval: (i64, i64),
    offset_at: &dyn Fn(i64) -> UtcOffset,
) {
    let (started_at, ended_at) = interval;
    if ended_at <= started_at {
        return;
    }
    let mut cursor = started_at;
    while cursor < ended_at {
        let Ok(utc) = OffsetDateTime::from_unix_timestamp(cursor) else {
            break;
        };
        let offset = offset_at(cursor);
        let local = utc.to_offset(offset);
        let date = local.date();
        let Some(next_date) = date.next_day() else {
            break;
        };
        let approx_midnight = next_date.midnight().assume_offset(offset).unix_timestamp();
        let next_offset = offset_at(approx_midnight);
        let next_midnight = next_date
            .midnight()
            .assume_offset(next_offset)
            .unix_timestamp();
        let segment_end = ended_at.min(next_midnight.max(cursor.saturating_add(1)));
        let seconds = segment_end.saturating_sub(cursor) as u64;
        if seconds == 0 {
            break;
        }
        let day = days.entry(date_key(date)).or_default();
        day.total_seconds = day.total_seconds.saturating_add(seconds);
        day.session_count = day.session_count.saturating_add(1);
        let client = day
            .clients
            .entry((
                session.client_installation_id.clone(),
                session.client_id.clone(),
                session.version.clone(),
                session.client_name.clone(),
            ))
            .or_default();
        client.seconds = client.seconds.saturating_add(seconds);
        client.sessions = client.sessions.saturating_add(1);
        client.last_played_at = Some(
            client
                .last_played_at
                .map_or(ended_at, |previous| previous.max(ended_at)),
        );
        cursor = segment_end;
    }
}

fn local_offset_at(timestamp: i64) -> UtcOffset {
    OffsetDateTime::from_unix_timestamp(timestamp)
        .ok()
        .and_then(|datetime| UtcOffset::local_offset_at(datetime).ok())
        .unwrap_or(UtcOffset::UTC)
}

fn date_key(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

const TEMP_SESSION_FLAGS_FILE: &str = "temp-sessions.json";

pub(crate) fn temp_session_flags_path(data_root: &Path) -> PathBuf {
    data_root.join(TEMP_SESSION_FLAGS_FILE)
}

/// 读取持久化的临时配置脚本会话标记；缺失或损坏时回退为空集合。
pub(crate) fn load_temp_session_flags(data_root: &Path) -> std::collections::HashSet<String> {
    std::fs::read_to_string(temp_session_flags_path(data_root))
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .map(|ids| ids.into_iter().collect())
        .unwrap_or_default()
}

impl Backend {
    /// 读取首页游玩历史聚合数据。
    pub fn playtime_history(&self) -> Result<PlaytimeHistory, ManagerError> {
        playtime_history_from_registry(&self.registry, current_unix_timestamp())
    }

    /// 在启动器启动时结算已退出进程遗留的进行中会话。
    pub(crate) fn settle_open_play_sessions(&self) {
        let Ok(open_sessions) = self.registry.list_open_play_sessions() else {
            return;
        };
        let now = current_unix_timestamp();
        for session in open_sessions {
            if crate::process::is_client_running(Path::new(&session.executable_path))
                .unwrap_or(false)
            {
                continue;
            }
            let ended_at = session
                .last_seen_at
                .max(session.started_at)
                .min(now.max(session.started_at));
            if let Err(error) = self.registry.finish_play_session(session.id, ended_at) {
                log::error!("failed to settle stale play session: {error}");
            }
            if let Some(client_id) = session.client_installation_id.as_deref() {
                self.finish_config_session_on_exit(client_id);
            }
        }
    }

    /// 启动时处理没有对应打开会话的残留临时脚本标志，重试恢复快照并清理
    /// 崩溃或上次恢复失败留下的状态；仍有运行中会话的客户端跳过，避免覆盖正在进行的会话配置。
    pub(crate) fn settle_orphan_temp_sessions(&self) {
        let Ok(open_sessions) = self.registry.list_open_play_sessions() else {
            return;
        };
        let open_ids: std::collections::HashSet<String> = open_sessions
            .into_iter()
            .filter_map(|session| session.client_installation_id)
            .collect();
        let pending: Vec<String> = self
            .temp_session_installations
            .lock()
            .map(|flags| flags.iter().cloned().collect())
            .unwrap_or_default();
        for installation_id in pending {
            if open_ids.contains(&installation_id) {
                continue;
            }
            // 崩溃窗口内可能已标记临时脚本但尚未写入打开会话；进程仍在运行时不可恢复旧快照。
            if let Ok(Some(installation)) =
                self.registry.client_installation_by_id(&installation_id)
            {
                if crate::process::is_client_running(Path::new(&installation.executable_path))
                    .unwrap_or(true)
                {
                    continue;
                }
            }
            self.restore_stale_temp_session_if_flagged(&installation_id);
        }
    }

    /// 启动器重启后恢复仍在运行进程的会话监控。
    pub(crate) fn resume_running_play_sessions(&self) {
        let Ok(open_sessions) = self.registry.list_open_play_sessions() else {
            return;
        };
        for session in open_sessions {
            let path = PathBuf::from(&session.executable_path);
            if !crate::process::is_client_running(&path).unwrap_or(false) {
                let ended_at = session
                    .last_seen_at
                    .max(session.started_at)
                    .min(current_unix_timestamp().max(session.started_at));
                if let Err(error) = self.registry.finish_play_session(session.id, ended_at) {
                    log::error!("failed to settle stale play session: {error}");
                }
                if let Some(client_id) = session.client_installation_id.as_deref() {
                    self.finish_config_session_on_exit(client_id);
                }
                continue;
            }
            let backend = self.clone();
            let client_installation_id = session.client_installation_id.clone();
            let session_id = session.id;
            tokio::spawn(async move {
                backend
                    .poll_play_session(path, Some(session_id), client_installation_id)
                    .await;
            });
        }
    }

    /// 后台等待被启动的客户端退出，计时游玩会话并通知 UI 刷新状态。
    pub(crate) fn monitor_client_exit(
        &self,
        executable_path: String,
        client_installation_id: Option<String>,
        play_client: PlayClientInfo,
        observed_on_launch: bool,
    ) {
        let initial_session_id = if observed_on_launch {
            self.begin_play_session(&play_client, &executable_path, current_unix_timestamp())
        } else {
            None
        };
        let backend = self.clone();
        let events = self.events.clone();
        tokio::spawn(async move {
            let path = PathBuf::from(&executable_path);
            let mut observed = observed_on_launch;
            let mut session_id = initial_session_id;
            if !observed {
                for _ in 0..MONITOR_STARTUP_MAX_POLLS {
                    match crate::process::is_client_running(&path) {
                        Ok(true) => {
                            observed = true;
                            break;
                        }
                        Ok(false) => {}
                        Err(_) => {
                            if let Some(id) = client_installation_id.as_deref() {
                                backend.restore_stale_temp_session_if_flagged(id);
                            }
                            return;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(MONITOR_STARTUP_POLL_INTERVAL_MS))
                        .await;
                }
                if !observed {
                    if let Some(id) = client_installation_id.as_deref() {
                        backend.restore_stale_temp_session_if_flagged(id);
                    }
                    return;
                }
                session_id = backend.begin_play_session(
                    &play_client,
                    &executable_path,
                    current_unix_timestamp(),
                );
                if session_id.is_some() {
                    events.emit(AppEvent::PlaytimeChanged);
                }
            }
            backend
                .poll_play_session(path, session_id, client_installation_id)
                .await;
        });
    }

    /// 写入一条新的游玩会话；写入失败时只记录日志，不阻断游戏启动。
    pub(crate) fn begin_play_session(
        &self,
        client: &PlayClientInfo,
        executable_path: &str,
        started_at: i64,
    ) -> Option<i64> {
        match self.registry.start_play_session(NewPlaySession {
            client_installation_id: client.installation_id.as_deref(),
            client_name: &client.display_name,
            client_id: &client.client_id,
            version: client.version.as_deref(),
            executable_path,
            started_at,
            last_seen_at: started_at,
        }) {
            Ok(Some(id)) => Some(id),
            Ok(None) => None,
            Err(error) => {
                log::error!("failed to start play session: {error}");
                None
            }
        }
    }

    /// 每秒检查进程是否仍在运行，定期写入心跳并在退出时结算会话。
    pub(crate) async fn poll_play_session(
        &self,
        path: PathBuf,
        session_id: Option<i64>,
        client_installation_id: Option<String>,
    ) {
        let mut ticks: u32 = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            match crate::process::is_client_running(&path) {
                Ok(true) => {}
                Ok(false) | Err(_) => break,
            }
            ticks = ticks.saturating_add(1);
            if ticks.is_multiple_of(15) {
                if let Some(id) = session_id {
                    if let Err(error) = self
                        .registry
                        .heartbeat_play_session(id, current_unix_timestamp())
                    {
                        log::error!("failed to heartbeat play session: {error}");
                    }
                }
            }
        }
        if let Some(id) = session_id {
            self.settle_play_session(id).await;
        }
        if let Some(installation_id) = client_installation_id.as_deref() {
            self.finish_config_session_on_exit(installation_id);
        }
        self.events.emit(AppEvent::ClientExited {
            client_installation_id,
        });
    }

    /// 客户端退出后的配置收尾：临时脚本会话恢复快照（失败时保留标志与快照以便重试），
    /// 普通会话则把当前共享配置回写到活动方案。
    fn finish_config_session_on_exit(&self, installation_id: &str) {
        if !self.temp_session_flagged(installation_id) {
            self.sync_active_config_for_installation(installation_id);
            return;
        }
        match self.restore_temp_session_snapshot(installation_id) {
            Ok(_) => self.clear_temp_session_flag(installation_id),
            Err(error) => {
                log::error!("failed to restore temp session config snapshot: {error}");
            }
        }
    }

    /// 启动器重启或未观测到进程时的临时会话收尾：只处理已标记临时脚本的会话。
    fn restore_stale_temp_session_if_flagged(&self, installation_id: &str) {
        if !self.temp_session_flagged(installation_id) {
            return;
        }
        match self.restore_temp_session_snapshot(installation_id) {
            Ok(_) => self.clear_temp_session_flag(installation_id),
            Err(error) => {
                log::error!("failed to restore stale temp session config snapshot: {error}");
            }
        }
    }

    fn temp_session_flagged(&self, installation_id: &str) -> bool {
        self.temp_session_installations
            .lock()
            .map(|flags| flags.contains(installation_id))
            .unwrap_or(false)
    }

    /// 标记该安装记录本次启动使用临时配置脚本，并持久化到数据目录。
    pub(crate) fn mark_temp_session_flag(&self, installation_id: &str) {
        let inserted = self
            .temp_session_installations
            .lock()
            .map(|mut set| set.insert(installation_id.to_string()))
            .unwrap_or(false);
        if inserted {
            self.persist_temp_session_flags();
        }
    }

    /// 清除安装记录的“本次启动脚本”标记并持久化。
    pub(crate) fn clear_temp_session_flag(&self, installation_id: &str) {
        let removed = self
            .temp_session_installations
            .lock()
            .map(|mut set| set.remove(installation_id))
            .unwrap_or(false);
        if removed {
            self.persist_temp_session_flags();
        }
    }

    fn persist_temp_session_flags(&self) {
        let Ok(_io_guard) = self.temp_session_persist_lock.lock() else {
            return;
        };
        let Ok(mut ids): Result<Vec<String>, _> = self
            .temp_session_installations
            .lock()
            .map(|set| set.iter().cloned().collect())
        else {
            return;
        };
        ids.sort();
        let path = temp_session_flags_path(&self.data_root);
        let Ok(bytes) = serde_json::to_vec_pretty(&ids) else {
            return;
        };
        if let Some(parent) = path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                log::error!("failed to create temp session flag dir: {error}");
                return;
            }
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let tmp = path.with_extension(format!("json.tmp-{}-{nanos}", std::process::id()));
        if let Err(error) = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, &path))
        {
            let _ = std::fs::remove_file(&tmp);
            log::error!("failed to persist temp session flags: {error}");
        }
    }

    /// 结算游玩会话；SQLite 短暂失败时指数退避重试。
    async fn settle_play_session(&self, session_id: i64) {
        let mut wait = Duration::from_secs(1);
        for attempt in 1..=5 {
            match self
                .registry
                .finish_play_session(session_id, current_unix_timestamp())
            {
                Ok(()) => return,
                Err(error) if attempt < 5 => {
                    log::error!("failed to finish play session (attempt {attempt}): {error}");
                    tokio::time::sleep(wait).await;
                    wait = wait.saturating_mul(2).min(Duration::from_secs(30));
                }
                Err(error) => {
                    log::error!("failed to finish play session after retries: {error}");
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../test/playtime.rs"]
mod tests;
