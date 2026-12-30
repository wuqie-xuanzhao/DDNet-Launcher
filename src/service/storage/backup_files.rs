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
    /// 创建时是否写入了配置方案目录（含 QmClient 凭据）。
    #[serde(default)]
    has_config_profiles: bool,
}

/// 恢复前已校验的备份来源。
pub(super) struct RestoreSource {
    /// 备份目录名。
    pub(super) id: String,
    /// 备份中的数据库文件路径。
    pub(super) database: PathBuf,
    /// 备份中的启动器状态配置。
    pub(super) launcher_state: Option<LauncherState>,
    /// 备份中的配置方案目录（含凭据文件）。
    pub(super) config_profiles: Option<PathBuf>,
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
        let stats = super::analysis::tree_stats(&path);
        backups.push(BackupEntry {
            id,
            created_at: meta.created_at,
            size_bytes: stats.bytes,
            file_count: stats.files,
            has_launcher_state: meta.has_launcher_state
                && path.join(paths::LAUNCHER_STATE_FILE_NAME).is_file(),
            has_config_profiles: meta.has_config_profiles && path.join("config_profiles").is_dir(),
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
    has_config_profiles: bool,
) -> Result<(), ManagerError> {
    let meta = BackupMeta {
        schema_version: BACKUP_META_SCHEMA_VERSION,
        created_at: created_at.to_string(),
        has_launcher_state,
        has_config_profiles,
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
    let meta = read_backup_meta(&path)?;
    let database = path.join(paths::DATABASE_FILE_NAME);
    validate_backup_database(&database)?;
    let launcher_state = read_backup_launcher_state(&path)?;
    let config_profiles_dir = path.join("config_profiles");
    if meta.has_config_profiles && !config_profiles_dir.is_dir() {
        return Err(ManagerError::Internal(
            "备份元数据标记包含配置方案，但配置方案目录缺失。".to_string(),
        ));
    }
    validate_config_profiles_backup(&config_profiles_dir)?;
    Ok(RestoreSource {
        id,
        database,
        launcher_state,
        config_profiles: config_profiles_dir.is_dir().then_some(config_profiles_dir),
    })
}

/// 递归复制目录（拒绝符号链接与特殊文件），用于备份和恢复配置方案。
pub(super) fn copy_tree(source: &Path, destination: &Path) -> Result<(), ManagerError> {
    for entry in walkdir::WalkDir::new(source).follow_links(false) {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取备份源目录失败：{error}")))?;
        let relative = entry
            .path()
            .strip_prefix(source)
            .map_err(|error| ManagerError::Internal(format!("解析备份相对路径失败：{error}")))?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let target = destination.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|error| ManagerError::Internal(format!("创建备份目录失败：{error}")))?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    ManagerError::Internal(format!("创建备份目录失败：{error}"))
                })?;
            }
            fs::copy(entry.path(), &target)
                .map_err(|error| ManagerError::Internal(format!("复制备份文件失败：{error}")))?;
        } else {
            return Err(ManagerError::Internal(format!(
                "备份源包含不支持的符号链接或特殊文件：{}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

/// 校验备份中的配置方案目录只包含普通文件/目录且可读。
fn validate_config_profiles_backup(dir: &Path) -> Result<(), ManagerError> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(dir).follow_links(false) {
        let entry = entry.map_err(|error| {
            ManagerError::Internal(format!("读取备份配置方案目录失败：{error}"))
        })?;
        let file_type = entry.file_type();
        if !file_type.is_dir() && !file_type.is_file() {
            return Err(ManagerError::Internal(format!(
                "备份配置方案包含不支持的符号链接或特殊文件：{}",
                entry.path().display()
            )));
        }
    }
    Ok(())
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

/// 严格校验备份元数据标记与启动器配置文件是否一致，并检查配置字段完整性。
pub(super) fn verify_backup_launcher_state(
    backup_root: &Path,
    backup_id: &str,
) -> Result<(), ManagerError> {
    let path = backup_root.join(backup_id);
    let meta = read_backup_meta(&path)?;
    let state_path = path.join(paths::LAUNCHER_STATE_FILE_NAME);
    let state_exists = state_path.exists();
    if meta.has_launcher_state && !state_exists {
        return Err(ManagerError::Internal(
            "备份元数据标记包含启动器配置，但启动器配置文件缺失。".to_string(),
        ));
    }
    if !meta.has_launcher_state && state_exists {
        return Err(ManagerError::Internal(
            "备份元数据标记不包含启动器配置，但备份中存在启动器配置文件。".to_string(),
        ));
    }
    if state_exists {
        validate_launcher_state_file(&state_path)?;
    }
    Ok(())
}

/// 严格校验备份中的启动器配置文件，要求关键字段存在且内容可解析。
fn validate_launcher_state_file(state_path: &Path) -> Result<(), ManagerError> {
    let content = fs::read_to_string(state_path)
        .map_err(|error| ManagerError::Internal(format!("无法读取备份中的启动器配置：{error}")))?;
    let value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|error| ManagerError::Internal(format!("备份中的启动器配置已损坏：{error}")))?;
    let Some(object) = value.as_object() else {
        return Err(ManagerError::Internal(
            "备份中的启动器配置格式无效。".to_string(),
        ));
    };
    if !object.contains_key("schema_version") || !object.contains_key("onboarding_step") {
        return Err(ManagerError::Internal(
            "备份中的启动器配置缺少必要字段。".to_string(),
        ));
    }
    serde_json::from_value::<LauncherState>(value)
        .map(|_| ())
        .map_err(|error| ManagerError::Internal(format!("备份中的启动器配置已损坏：{error}")))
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

/// 判断目录名是否符合生成的备份标识形态（时间戳或 `backup-` 前缀）。
pub(super) fn is_backup_id_shape(name: &str) -> bool {
    if name
        .strip_prefix("backup-")
        .is_some_and(|suffix| !suffix.is_empty())
    {
        return true;
    }
    let bytes = name.as_bytes();
    let has_timestamp = bytes.len() >= 15
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'-'
        && bytes[9..15].iter().all(u8::is_ascii_digit);
    if !has_timestamp {
        return false;
    }
    if bytes.len() == 15 {
        return true;
    }
    bytes.len() > 16 && bytes[15] == b'-' && bytes[16..].iter().all(u8::is_ascii_digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup_fixture(has_launcher_state: bool) -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().expect("临时目录");
        let dir = root.path().join("20260101-000000");
        fs::create_dir_all(&dir).expect("创建备份目录");
        fs::write(dir.join(paths::DATABASE_FILE_NAME), b"").expect("写入数据库占位");
        write_backup_meta(&dir, "2026-01-01T00:00:00Z", has_launcher_state, false)
            .expect("写入备份元数据");
        (root, dir)
    }

    fn verify_state(root: &tempfile::TempDir) -> Result<(), ManagerError> {
        verify_backup_launcher_state(root.path(), "20260101-000000")
    }

    #[test]
    fn backup_id_shape_matches_generated_forms() {
        for valid in ["20260101-000000", "20260101-000000-12", "backup-123"] {
            assert!(is_backup_id_shape(valid), "{valid} 应被视为备份标识");
        }
        for invalid in [
            "live-data",
            "20260101-00000",
            "20260101-000000-x",
            "backup-",
        ] {
            assert!(!is_backup_id_shape(invalid), "{invalid} 不应被视为备份标识");
        }
    }

    #[test]
    fn verify_backup_launcher_state_rejects_metadata_mismatch() {
        let (root, _) = backup_fixture(true);
        let missing = verify_state(&root).expect_err("标记含配置但文件缺失应失败");
        assert!(missing.to_string().contains("缺失"));

        let (root, dir) = backup_fixture(false);
        fs::write(
            dir.join(paths::LAUNCHER_STATE_FILE_NAME),
            r#"{"schema_version":1,"onboarding_step":"completed"}"#,
        )
        .expect("写入启动器配置");
        let extra = verify_state(&root).expect_err("标记无配置但文件存在应失败");
        assert!(extra.to_string().contains("存在"));
    }

    #[test]
    fn verify_backup_launcher_state_requires_complete_object() {
        let (root, dir) = backup_fixture(true);
        let state_file = dir.join(paths::LAUNCHER_STATE_FILE_NAME);
        fs::write(&state_file, b"{}").expect("写入空配置");
        let incomplete = verify_state(&root).expect_err("缺少必要字段应失败");
        assert!(incomplete.to_string().contains("缺少必要字段"));
        fs::write(&state_file, b"[]").expect("写入非对象配置");
        let non_object = verify_state(&root).expect_err("非对象配置应失败");
        assert!(non_object.to_string().contains("格式无效"));
        fs::write(
            &state_file,
            r#"{"schema_version":1,"onboarding_step":"completed"}"#,
        )
        .expect("写入完整配置");
        verify_state(&root).expect("完整配置应通过校验");
    }
}
