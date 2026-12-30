//! 配置方案自动备份写入实现。

use super::storage::{
    build_file_entries, prune_backups, unique_backup_id, write_files_atomic, write_json_atomic,
};
use super::{now_rfc3339, BackupMeta, ConfigProfileStore, MAX_BACKUPS_PER_CLIENT};
use crate::error::ManagerError;
use crate::models::ConfigBackupEntry;
use std::fs;

impl ConfigProfileStore {
    /// 写入一份自动备份，带文件摘要清单，并按数量上限裁剪旧备份。
    pub(super) fn write_backup(
        &self,
        client_id: &str,
        profile_id: Option<String>,
        reason: &str,
        files: &[(String, Vec<u8>)],
    ) -> Result<(), ManagerError> {
        let backup_dir = self.backups_dir(client_id)?;
        fs::create_dir_all(&backup_dir)
            .map_err(|error| ManagerError::Internal(format!("创建配置备份目录失败：{error}")))?;
        let id = unique_backup_id(&backup_dir);
        let dir = backup_dir.join(&id);
        let entry = ConfigBackupEntry {
            id,
            client_id: client_id.to_string(),
            profile_id,
            reason: reason.to_string(),
            created_at: now_rfc3339(),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
        };
        let file_entries = build_file_entries(client_id, files)?;
        write_files_atomic(&dir.join("files"), client_id, files)?;
        write_json_atomic(
            &dir.join("backup.json"),
            &BackupMeta {
                entry,
                file_entries,
            },
        )?;
        prune_backups(&backup_dir, MAX_BACKUPS_PER_CLIENT);
        Ok(())
    }
}
