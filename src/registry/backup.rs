//! 应用数据库快照与从备份恢复。

use super::ClientRegistry;
use crate::error::ManagerError;
use rusqlite::{Connection, OptionalExtension};
use std::path::Path;

/// 需要随备份完整保存与恢复的业务表（顺序与初始化 schema 一致）。
const CORE_TABLES: [&str; 6] = [
    "client_installations",
    "app_settings",
    "download_jobs",
    "install_history",
    "client_fingerprints",
    "play_sessions",
];

/// 运行中 SQLite 连接执行快照或从备份恢复所需的注册表能力。
impl ClientRegistry {
    /// 使用 `VACUUM INTO` 把当前数据库导出为一致的快照文件。
    ///
    /// 目标文件必须不存在；`VACUUM INTO` 会同时包含 WAL 中尚未检查点的事务。
    pub(crate) fn snapshot_database_to(&self, target: &Path) -> Result<(), ManagerError> {
        if target.exists() {
            return Err(ManagerError::Internal(
                "backup snapshot target already exists".to_string(),
            ));
        }
        let conn = self.lock_conn()?;
        let target_text = target.to_string_lossy();
        conn.execute("VACUUM INTO ?1", rusqlite::params![target_text.as_ref()])
            .map(|_| ())
            .map_err(|error| {
                ManagerError::Internal(format!("failed to snapshot database: {error}"))
            })
    }

    /// 用备份数据库覆盖当前数据库中的全部业务表。
    ///
    /// 先校验备份包含的核心表及字段与当前 schema 兼容，再在同一事务中替换全部行；
    /// 任意步骤失败都会回滚，当前数据保持不变。
    pub(crate) fn restore_database_from(&self, source: &Path) -> Result<(), ManagerError> {
        let mut conn = self.lock_conn()?;
        let source_text = source.to_string_lossy().to_string();
        conn.execute(
            "ATTACH DATABASE ?1 AS backup_src",
            rusqlite::params![source_text],
        )
        .map_err(|error| {
            ManagerError::Internal(format!("failed to attach backup database: {error}"))
        })?;
        let restore_result = restore_attached_tables(&mut conn);
        let detach_result = conn
            .execute("DETACH DATABASE backup_src", [])
            .map(|_| ())
            .map_err(|error| {
                ManagerError::Internal(format!("failed to detach backup database: {error}"))
            });
        match (restore_result, detach_result) {
            (Err(error), _) => Err(error),
            (Ok(()), Err(error)) => Err(error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    /// 以只读方式校验备份数据库的核心表与列结构是否与当前注册表兼容。
    pub(crate) fn validate_backup_schema(&self, source: &Path) -> Result<(), ManagerError> {
        let current = self.lock_conn()?;
        let backup = open_read_only_database(source)?;
        collect_schema_plan(&current, |table| table_columns(&backup, None, table)).map(|_| ())
    }
}

/// 校验备份 schema 并在事务内用备份数据替换当前表数据。
fn restore_attached_tables(conn: &mut Connection) -> Result<(), ManagerError> {
    let plan = build_restore_plan(conn)?;
    let tx = conn.transaction().map_err(|error| {
        ManagerError::Internal(format!("failed to start restore transaction: {error}"))
    })?;
    for (table, columns) in &plan {
        let column_list = columns
            .iter()
            .map(|column| quote_identifier(column))
            .collect::<Vec<_>>()
            .join(", ");
        let statement = format!(
            "DELETE FROM main.{}; INSERT INTO main.{} ({column_list}) SELECT {column_list} FROM backup_src.{};",
            quote_identifier(table),
            quote_identifier(table),
            quote_identifier(table),
        );
        tx.execute_batch(&statement).map_err(|error| {
            ManagerError::Internal(format!("failed to restore table {table}: {error}"))
        })?;
    }
    sync_play_sessions_sequence(&tx)?;
    tx.commit().map_err(|error| {
        ManagerError::Internal(format!("failed to commit restore transaction: {error}"))
    })
}

/// 读取并校验每个核心表在当前库与备份库中的列集合是否一致。
fn build_restore_plan(conn: &Connection) -> Result<Vec<(String, Vec<String>)>, ManagerError> {
    collect_schema_plan(conn, |table| table_columns(conn, Some("backup_src"), table))
}

/// 逐表比较当前数据库与备份数据库的核心表列集合，返回当前表的列顺序。
fn collect_schema_plan(
    current: &Connection,
    read_backup_columns: impl Fn(&str) -> Result<Vec<String>, ManagerError>,
) -> Result<Vec<(String, Vec<String>)>, ManagerError> {
    let mut plan = Vec::with_capacity(CORE_TABLES.len());
    for table in CORE_TABLES {
        let current_columns = table_columns(current, None, table)?;
        if current_columns.is_empty() {
            return Err(ManagerError::Internal(format!(
                "current database missing core table: {table}"
            )));
        }
        let mut backup_columns = read_backup_columns(table)?;
        if backup_columns.is_empty() {
            return Err(ManagerError::Internal(format!(
                "备份数据库缺少数据表 {table}，无法恢复。"
            )));
        }
        let mut current_sorted = current_columns.clone();
        current_sorted.sort();
        backup_columns.sort();
        if current_sorted != backup_columns {
            return Err(ManagerError::Internal(format!(
                "备份数据库结构（{table}）与当前启动器版本不兼容，无法恢复。"
            )));
        }
        plan.push((table.to_string(), current_columns));
    }
    Ok(plan)
}

/// 以只读方式打开 SQLite 数据库，避免校验过程写入备份文件。
fn open_read_only_database(path: &Path) -> Result<Connection, ManagerError> {
    Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| ManagerError::Internal(format!("无法打开备份数据库：{error}")))
}

/// 读取指定 schema 下表的列名（按建表顺序）；表不存在时返回空列表。
fn table_columns(
    conn: &Connection,
    schema: Option<&str>,
    table: &str,
) -> Result<Vec<String>, ManagerError> {
    let pragma = match schema {
        Some(schema) => format!("PRAGMA {schema}.table_info(\"{table}\")"),
        None => format!("PRAGMA table_info(\"{table}\")"),
    };
    let mut statement = conn.prepare(&pragma).map_err(|error| {
        ManagerError::Internal(format!("failed to inspect table {table}: {error}"))
    })?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| {
            ManagerError::Internal(format!("failed to query table columns {table}: {error}"))
        })?;
    let mut columns = Vec::new();
    for column in rows {
        columns.push(column.map_err(|error| {
            ManagerError::Internal(format!("failed to read table column {table}: {error}"))
        })?);
    }
    Ok(columns)
}

/// 同步 `play_sessions` 的自增序列，避免恢复后新记录复用已被清理的 ID。
fn sync_play_sessions_sequence(tx: &rusqlite::Transaction<'_>) -> Result<(), ManagerError> {
    let has_backup_sequence: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM backup_src.sqlite_master WHERE type = 'table' AND name = 'sqlite_sequence')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| {
            ManagerError::Internal(format!("failed to inspect backup sequence table: {error}"))
        })?;
    let sequence: Option<i64> = if has_backup_sequence {
        tx.query_row(
            "SELECT seq FROM backup_src.sqlite_sequence WHERE name = 'play_sessions'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| {
            ManagerError::Internal(format!(
                "failed to read backup play_sessions sequence: {error}"
            ))
        })?
    } else {
        None
    };
    tx.execute(
        "DELETE FROM main.sqlite_sequence WHERE name = 'play_sessions'",
        [],
    )
    .map_err(|error| {
        ManagerError::Internal(format!("failed to reset play_sessions sequence: {error}"))
    })?;
    if let Some(sequence) = sequence {
        tx.execute(
            "INSERT INTO main.sqlite_sequence (name, seq) VALUES ('play_sessions', ?1)",
            rusqlite::params![sequence],
        )
        .map_err(|error| {
            ManagerError::Internal(format!("failed to restore play_sessions sequence: {error}"))
        })?;
    }
    Ok(())
}

/// 对 SQLite 标识符做双引号转义，避免表名/列名被当作语法片段。
fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
