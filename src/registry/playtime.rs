//! 游玩会话记录的持久化。

use super::ClientRegistry;
use crate::error::ManagerError;
use crate::models::playtime::PlaySessionRecord;
use rusqlite::{params, Row};

/// 新建游玩会话的写入参数。
pub(crate) struct NewPlaySession<'a> {
    /// 对应客户端安装记录 ID，未知时为 `None`。
    pub client_installation_id: Option<&'a str>,
    /// 客户端展示名称。
    pub client_name: &'a str,
    /// 客户端类型标识。
    pub client_id: &'a str,
    /// 客户端版本号。
    pub version: Option<&'a str>,
    /// 客户端可执行文件路径。
    pub executable_path: &'a str,
    /// 会话开始时间（Unix 秒）。
    pub started_at: i64,
    /// 最近一次确认进程运行的时间（Unix 秒）。
    pub last_seen_at: i64,
}

impl ClientRegistry {
    /// 写入一条进行中的游玩会话，返回会话 ID。
    ///
    /// 同一可执行文件已有进行中会话时不重复创建，返回 `Ok(None)`。
    pub(crate) fn start_play_session(
        &self,
        session: NewPlaySession<'_>,
    ) -> Result<Option<i64>, ManagerError> {
        let conn = self.lock_conn()?;
        let tx = conn.unchecked_transaction().map_err(|error| {
            ManagerError::Internal(format!("failed to start play session transaction: {error}"))
        })?;
        let open_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM play_sessions
                 WHERE ended_at IS NULL AND executable_path = ?1 COLLATE NOCASE",
                params![session.executable_path],
                |row| row.get(0),
            )
            .map_err(|error| {
                ManagerError::Internal(format!("failed to check open play session: {error}"))
            })?;
        if open_count > 0 {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO play_sessions (
                client_installation_id, client_name, client_id, version,
                executable_path, started_at, ended_at, last_seen_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            params![
                session.client_installation_id,
                session.client_name,
                session.client_id,
                session.version,
                session.executable_path,
                session.started_at,
                session.last_seen_at
            ],
        )
        .map_err(|error| {
            ManagerError::Internal(format!("failed to start play session: {error}"))
        })?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|error| {
            ManagerError::Internal(format!("failed to commit play session: {error}"))
        })?;
        Ok(Some(id))
    }

    /// 更新进行中会话的最近存活时间，只前进不倒退。
    pub(crate) fn heartbeat_play_session(&self, id: i64, seen_at: i64) -> Result<(), ManagerError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE play_sessions
             SET last_seen_at = MAX(last_seen_at, ?2)
             WHERE id = ?1 AND ended_at IS NULL",
            params![id, seen_at],
        )
        .map(|_| ())
        .map_err(|error| {
            ManagerError::Internal(format!("failed to heartbeat play session: {error}"))
        })
    }

    /// 结束一条进行中会话；结束时间不会早于开始时间。
    pub(crate) fn finish_play_session(&self, id: i64, ended_at: i64) -> Result<(), ManagerError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE play_sessions
             SET ended_at = MAX(started_at, last_seen_at, ?2),
                 last_seen_at = MAX(last_seen_at, started_at, ?2)
             WHERE id = ?1 AND ended_at IS NULL",
            params![id, ended_at],
        )
        .map(|_| ())
        .map_err(|error| ManagerError::Internal(format!("failed to finish play session: {error}")))
    }

    /// 列出所有尚未结束的游玩会话。
    pub(crate) fn list_open_play_sessions(&self) -> Result<Vec<PlaySessionRecord>, ManagerError> {
        let conn = self.lock_conn()?;
        let mut statement = conn
            .prepare(
                "SELECT id, client_installation_id, client_name, client_id, version,
                        executable_path, started_at, ended_at, last_seen_at
                 FROM play_sessions
                 WHERE ended_at IS NULL
                 ORDER BY started_at ASC, id ASC",
            )
            .map_err(|error| {
                ManagerError::Internal(format!("failed to query open play sessions: {error}"))
            })?;
        let rows = statement
            .query_map([], row_to_play_session)
            .map_err(|error| {
                ManagerError::Internal(format!("failed to read open play sessions: {error}"))
            })?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row.map_err(|error| {
                ManagerError::Internal(format!("failed to parse open play session: {error}"))
            })?);
        }
        Ok(sessions)
    }

    /// 按开始时间升序列出全部游玩会话。
    pub(crate) fn list_play_sessions(&self) -> Result<Vec<PlaySessionRecord>, ManagerError> {
        let conn = self.lock_conn()?;
        let mut statement = conn
            .prepare(
                "SELECT id, client_installation_id, client_name, client_id, version,
                        executable_path, started_at, ended_at, last_seen_at
                 FROM play_sessions
                 ORDER BY started_at ASC, id ASC",
            )
            .map_err(|error| {
                ManagerError::Internal(format!("failed to query play sessions: {error}"))
            })?;
        let rows = statement
            .query_map([], row_to_play_session)
            .map_err(|error| {
                ManagerError::Internal(format!("failed to read play sessions: {error}"))
            })?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row.map_err(|error| {
                ManagerError::Internal(format!("failed to parse play session: {error}"))
            })?);
        }
        Ok(sessions)
    }
}

fn row_to_play_session(row: &Row<'_>) -> rusqlite::Result<PlaySessionRecord> {
    Ok(PlaySessionRecord {
        id: row.get(0)?,
        client_installation_id: row.get(1)?,
        client_name: row.get(2)?,
        client_id: row.get(3)?,
        version: row.get(4)?,
        executable_path: row.get(5)?,
        started_at: row.get(6)?,
        ended_at: row.get(7)?,
        last_seen_at: row.get(8)?,
    })
}
