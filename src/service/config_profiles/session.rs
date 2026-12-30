//! 临时配置脚本会话的启动前快照保存与退出后恢复。

use super::storage::{
    apply_files_with_rollback, build_file_entries, read_profile_files, validate_client_id,
    validate_token, write_files_atomic, write_json_atomic,
};
use super::{collect_profile_files, ConfigProfileStore, MAX_PROFILE_FILES};
use crate::error::ManagerError;
use crate::models::ConfigProfileFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// 临时会话快照清单。
#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionSnapshot {
    schema_version: u32,
    client_id: String,
    installation_id: String,
    file_entries: Vec<ConfigProfileFile>,
}

impl ConfigProfileStore {
    fn session_snapshot_dir(&self, installation_id: &str) -> Result<PathBuf, ManagerError> {
        validate_token(installation_id, "安装记录 ID")?;
        Ok(self
            .data_root
            .join("temp_session_snapshots")
            .join(installation_id))
    }

    /// 在临时脚本启动前保存当前共享配置快照；先清掉旧会话残留。
    pub(crate) fn save_session_snapshot(
        &self,
        client_id: &str,
        installation_id: &str,
    ) -> Result<(), ManagerError> {
        validate_client_id(client_id)?;
        let dir = self.session_snapshot_dir(installation_id)?;
        let config_dir = self.config_dir(client_id)?;
        let files = collect_profile_files(client_id, &config_dir)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "当前配置目录没有可保存的快照文件，无法启用退出后恢复。".to_string(),
            ));
        }
        if files.len() > MAX_PROFILE_FILES {
            return Err(ManagerError::Internal(
                "配置快照文件数量超过上限。".to_string(),
            ));
        }
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .map_err(|error| ManagerError::Internal(format!("清理旧会话快照失败：{error}")))?;
        }
        let entries = build_file_entries(client_id, &files)?;
        let snapshot = SessionSnapshot {
            schema_version: 1,
            client_id: client_id.to_string(),
            installation_id: installation_id.to_string(),
            file_entries: entries,
        };
        write_files_atomic(&dir.join("files"), client_id, &files)?;
        write_json_atomic(&dir.join("session.json"), &snapshot)?;
        Ok(())
    }

    /// 清理指定安装记录的会话快照；不存在时视为成功。
    pub(crate) fn clear_session_snapshot(&self, installation_id: &str) -> Result<(), ManagerError> {
        let dir = self.session_snapshot_dir(installation_id)?;
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .map_err(|error| ManagerError::Internal(format!("清理会话快照失败：{error}")))?;
        }
        Ok(())
    }

    /// 退出后恢复启动前快照并同步活动方案；没有快照时返回 `false`。
    pub(crate) fn restore_session_snapshot(
        &self,
        installation_id: &str,
    ) -> Result<bool, ManagerError> {
        let dir = self.session_snapshot_dir(installation_id)?;
        let manifest_path = dir.join("session.json");
        if !manifest_path.is_file() {
            return Ok(false);
        }
        let text = fs::read_to_string(&manifest_path)
            .map_err(|error| ManagerError::Internal(format!("读取会话快照清单失败：{error}")))?;
        let snapshot: SessionSnapshot = serde_json::from_str(&text)
            .map_err(|error| ManagerError::Internal(format!("解析会话快照清单失败：{error}")))?;
        if snapshot.schema_version != 1 {
            return Err(ManagerError::Internal("不支持的会话快照版本。".to_string()));
        }
        validate_client_id(&snapshot.client_id)?;
        let snapshot_files = read_profile_files(&dir, &snapshot.client_id, &snapshot.file_entries)?;
        if snapshot_files.is_empty() {
            return Err(ManagerError::Internal(
                "会话快照没有可恢复的配置文件。".to_string(),
            ));
        }
        let config_dir = self.config_dir(&snapshot.client_id)?;
        let current_files = collect_profile_files(&snapshot.client_id, &config_dir)?;
        apply_files_with_rollback(
            &config_dir,
            &snapshot.client_id,
            &snapshot_files,
            &current_files,
            "恢复临时脚本前配置快照",
        )?;
        // 恢复后把当前共享配置写回活动方案，保持界面身份与磁盘一致。
        self.sync_active(&snapshot.client_id)?;
        let _ = fs::remove_dir_all(&dir);
        Ok(true)
    }
}
