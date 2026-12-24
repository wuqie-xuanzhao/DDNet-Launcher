//! 备份目录读取、校验与占用统计等文件系统辅助。

use super::BackupEntry;
use crate::error::ManagerError;
use crate::onboarding::LauncherState;
use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 备份元数据文件名。
pub(super) const BACKUP_META_FILE: &str = "backup.json";
/// 备份元数据当前结构版本。
const BACKUP_META_SCHEMA_VERSION: u32 = 1;
/// 备份目录遍历的最大深度，避免异常目录树拖慢统计。
const SIZE_SCAN_MAX_DEPTH: usize = 8;
/// 同一秒内创建备份时允许尝试的最大序号。
const MAX_BACKUP_ID_SUFFIX: u32 = 1000;

/// 备份目录元数据。
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct BackupMeta {
    /// 元数据结构版本。
    schema_version: u32,
    /// 创建时间（UTC RFC3339）。
    created_at: String,
    /// 创建时是否写入了启动器状态配置文件。
    has_launcher_state: bool,
}

/// 恢复前已校验的备份来源。
pub(super) struct RestoreSource {
    /// 备份目录名。
    pub(super) id: String,
    /// 备份中的数据库文件路径。
    pub(super) database: PathBuf,
    /// 备份中的启动器状态配置。
    pub(super) launcher_state: Option<LauncherState>,
}

/// 列出备份目录下全部有效备份，按目录标识倒序排列。
pub(super) fn list_backups(backup_root: &Path) -> Result<Vec<BackupEntry>, ManagerError> {
    let entries = match fs::read_dir(backup_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(ManagerError::Internal(format!("读取备份目录失败：{error}")));
        }
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取备份目录项失败：{error}")))?;
        let path = entry.path();
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let Some(id) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if id.starts_with('.') {
            continue;
        }
        let Ok(meta) = read_backup_meta(&path) else {
            continue;
        };
        backups.push(BackupEntry {
            id,
            created_at: meta.created_at,
            size_bytes: dir_size(&path),
            has_launcher_state: meta.has_launcher_state
                && path.join(paths::LAUNCHER_STATE_FILE_NAME).is_file(),
        });
    }
    backups.sort_by(|left, right| right.id.cmp(&left.id));
    Ok(backups)
}

/// 校验备份标识，拒绝包含路径分隔符或上级目录引用的输入。
pub(super) fn validate_backup_id(backup_id: &str) -> Result<String, ManagerError> {
    let trimmed = backup_id.trim();
    let valid = !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains(['/', '\\', ':', '\0']);
    if !valid {
        return Err(ManagerError::Internal("备份标识无效。".to_string()));
    }
    Ok(trimmed.to_string())
}

/// 写入备份元数据文件。
pub(super) fn write_backup_meta(
    dir: &Path,
    created_at: &str,
    has_launcher_state: bool,
) -> Result<(), ManagerError> {
    let meta = BackupMeta {
        schema_version: BACKUP_META_SCHEMA_VERSION,
        created_at: created_at.to_string(),
        has_launcher_state,
    };
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|error| ManagerError::Internal(format!("序列化备份元数据失败：{error}")))?;
    fs::write(dir.join(BACKUP_META_FILE), meta_json)
        .map_err(|error| ManagerError::Internal(format!("写入备份元数据失败：{error}")))?;
    Ok(())
}

/// 读取并校验备份目录元数据与数据库文件是否存在。
pub(super) fn read_backup_meta(dir: &Path) -> Result<BackupMeta, ManagerError> {
    let meta_text = fs::read_to_string(dir.join(BACKUP_META_FILE)).map_err(|error| {
        ManagerError::Internal(format!("failed to read backup metadata: {error}"))
    })?;
    let meta: BackupMeta = serde_json::from_str(&meta_text).map_err(|error| {
        ManagerError::Internal(format!("failed to parse backup metadata: {error}"))
    })?;
    if meta.schema_version != BACKUP_META_SCHEMA_VERSION {
        return Err(ManagerError::Internal(format!(
            "unsupported backup metadata version: {}",
            meta.schema_version
        )));
    }
    if !dir.join(paths::DATABASE_FILE_NAME).is_file() {
        return Err(ManagerError::Internal(
            "backup database file is missing".to_string(),
        ));
    }
    Ok(meta)
}

/// 读取并校验待恢复备份的数据库完整性与启动器配置。
pub(super) fn load_restore_source(
    backup_root: &Path,
    backup_id: &str,
) -> Result<RestoreSource, ManagerError> {
    let id = validate_backup_id(backup_id)?;
    let path = backup_root.join(&id);
    if let Err(error) = read_backup_meta(&path) {
        return Err(ManagerError::Internal(format!(
            "备份 {id} 不存在或元数据已损坏：{error}"
        )));
    }
    let database = path.join(paths::DATABASE_FILE_NAME);
    validate_backup_database(&database)?;
    let launcher_state = read_backup_launcher_state(&path)?;
    Ok(RestoreSource {
        id,
        database,
        launcher_state,
    })
}

/// 以只读方式打开备份数据库并执行 SQLite 完整性检查。
fn validate_backup_database(path: &Path) -> Result<(), ManagerError> {
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| ManagerError::Internal(format!("无法打开备份数据库：{error}")))?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| ManagerError::Internal(format!("无法校验备份数据库：{error}")))?;
    if check != "ok" {
        return Err(ManagerError::Internal(format!(
            "备份数据库完整性校验失败：{check}"
        )));
    }
    Ok(())
}

/// 读取备份中的启动器状态配置；不存在时返回 `None`，损坏时报错。
fn read_backup_launcher_state(dir: &Path) -> Result<Option<LauncherState>, ManagerError> {
    let state_path = dir.join(paths::LAUNCHER_STATE_FILE_NAME);
    if !state_path.is_file() {
        return Ok(None);
    }
    let content = fs::read_to_string(&state_path)
        .map_err(|error| ManagerError::Internal(format!("无法读取备份中的启动器配置：{error}")))?;
    let state = serde_json::from_str(&content)
        .map_err(|error| ManagerError::Internal(format!("备份中的启动器配置已损坏：{error}")))?;
    Ok(Some(state))
}

/// 以 UTC 时间构造备份目录标识前缀（`YYYYMMDD-HHMMSS`）。
pub(super) fn backup_id_base(now: OffsetDateTime) -> String {
    let created_at = now.format(&Rfc3339).unwrap_or_default();
    let digits: String = created_at
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .take(14)
        .collect();
    if digits.len() == 14 {
        format!("{}-{}", &digits[0..8], &digits[8..14])
    } else {
        format!("backup-{}", now.unix_timestamp())
    }
}

/// 为同一秒内的备份追加递增序号，避免覆盖已有目录。
pub(super) fn unique_backup_id(backup_root: &Path, base: &str) -> String {
    if !backup_root.join(base).exists() && !backup_root.join(format!(".creating-{base}")).exists() {
        return base.to_string();
    }
    for suffix in 1..MAX_BACKUP_ID_SUFFIX {
        let candidate = format!("{base}-{suffix}");
        if !backup_root.join(&candidate).exists() {
            return candidate;
        }
    }
    format!(
        "backup-{}",
        OffsetDateTime::now_utc().unix_timestamp_nanos()
    )
}

/// 读取单个文件大小；不存在或不可读时按 0 处理。
pub(super) fn file_size(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// 计算 SQLite 数据库文件与 `-wal` / `-shm` 侧车文件的总大小。
pub(super) fn database_total_bytes(database_path: &Path) -> u64 {
    file_size(database_path)
        + file_size(&sidecar_path(database_path, "-wal"))
        + file_size(&sidecar_path(database_path, "-shm"))
}

/// 在路径末尾追加 SQLite 侧车文件后缀。
fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

/// 递归统计目录下普通文件的总字节数（限制深度，错误条目忽略）。
pub(super) fn dir_size(root: &Path) -> u64 {
    walkdir::WalkDir::new(root)
        .max_depth(SIZE_SCAN_MAX_DEPTH)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.metadata().ok())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum()
}
