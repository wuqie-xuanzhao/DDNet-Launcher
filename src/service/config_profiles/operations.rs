//! 配置方案的应用与备份恢复操作（含机器本地文件过滤）。

use super::common::{collect_profile_files, filter_machine_local};
use super::storage::{
    apply_files_with_rollback, read_backup_meta, read_profile_files, replace_config_files,
    validate_client_id, validate_token,
};
use super::ConfigProfileStore;
use crate::error::ManagerError;
use crate::models::ConfigProfile;

impl ConfigProfileStore {
    /// 兼容旧调用：默认包含 `machine_local` 文件。
    #[cfg(test)]
    pub(crate) fn apply(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        self.apply_with_options(profile_id, true)
    }

    /// 按 `include_machine_local` 应用配置方案。
    pub(crate) fn apply_with_options(
        &self,
        profile_id: &str,
        include_machine_local: bool,
    ) -> Result<ConfigProfile, ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let active = self.load_active_map()?;
        if let Some(active_id) = active.get(&profile.client_id) {
            if active_id != &profile.id {
                if let Ok(active_profile) = self.read_profile(active_id) {
                    self.capture_current_into(&active_profile, "切换方案前自动保存")?;
                }
            }
        }
        let profile_dir = self.profile_dir(&profile.client_id, &profile.id)?;
        let source_all =
            read_profile_files(&profile_dir, &profile.client_id, &profile.file_entries)?;
        if source_all.is_empty() {
            return Err(ManagerError::Internal(
                "目标配置方案没有配置文件，拒绝应用。".to_string(),
            ));
        }
        let source_files =
            filter_machine_local(&profile.client_id, source_all, include_machine_local);
        if source_files.is_empty() {
            return Err(ManagerError::Internal(
                "目标配置方案只包含机器本地文件；已取消应用以避免清空当前配置，请显式确认包含机器文件。"
                    .to_string(),
            ));
        }
        let config_dir = self.config_dir(&profile.client_id)?;
        let current_all = collect_profile_files(&profile.client_id, &config_dir)?;
        self.backup_current(
            &profile.client_id,
            Some(profile.id.clone()),
            "应用方案前自动备份",
            &current_all,
        )?;
        let current_files =
            filter_machine_local(&profile.client_id, current_all, include_machine_local);
        apply_files_with_rollback(
            &config_dir,
            &profile.client_id,
            &source_files,
            &current_files,
            "应用配置方案",
        )?;
        if let Err(error) = self.set_active(&profile.client_id, &profile.id) {
            let target_paths: Vec<String> =
                source_files.iter().map(|(path, _)| path.clone()).collect();
            return match replace_config_files(
                &config_dir,
                &profile.client_id,
                &current_files,
                &target_paths,
            ) {
                Ok(()) => Err(error),
                Err(rollback) => Err(ManagerError::Internal(format!(
                    "设置活动方案失败：{error}；回滚当前配置也失败：{rollback}"
                ))),
            };
        }
        let mut updated = profile;
        updated.is_active = true;
        Ok(updated)
    }

    /// 兼容旧调用：默认恢复包含 `machine_local` 文件。
    #[cfg(test)]
    pub(crate) fn restore_backup(
        &self,
        client_id: &str,
        backup_id: &str,
    ) -> Result<(), ManagerError> {
        self.restore_backup_with_options(client_id, backup_id, true)
    }

    /// 按 `include_machine_local` 恢复配置备份。
    pub(crate) fn restore_backup_with_options(
        &self,
        client_id: &str,
        backup_id: &str,
        include_machine_local: bool,
    ) -> Result<(), ManagerError> {
        validate_client_id(client_id)?;
        validate_token(backup_id, "配置备份 ID")?;
        let backup_dir = self.backups_dir(client_id)?.join(backup_id);
        let meta = read_backup_meta(&backup_dir.join("backup.json"))?;
        if meta.entry.client_id != client_id {
            return Err(ManagerError::Internal(
                "配置备份与客户端类型不匹配。".to_string(),
            ));
        }
        let restore_all = read_profile_files(&backup_dir, client_id, &meta.file_entries)?;
        if restore_all.is_empty() {
            return Err(ManagerError::Internal(
                "配置备份中没有可恢复的配置文件。".to_string(),
            ));
        }
        let restore_files = filter_machine_local(client_id, restore_all, include_machine_local);
        if restore_files.is_empty() {
            return Err(ManagerError::Internal(
                "该备份只包含机器本地文件；已取消恢复以避免清空当前配置，请显式确认包含机器文件。"
                    .to_string(),
            ));
        }
        let config_dir = self.config_dir(client_id)?;
        let current_all = collect_profile_files(client_id, &config_dir)?;
        self.backup_current(
            client_id,
            meta.entry.profile_id.clone(),
            "恢复配置备份前自动备份",
            &current_all,
        )?;
        let current_files = filter_machine_local(client_id, current_all, include_machine_local);
        apply_files_with_rollback(
            &config_dir,
            client_id,
            &restore_files,
            &current_files,
            "恢复配置备份",
        )?;
        // 让活动账号跟随恢复后的共享配置，避免界面身份与实际配置不一致。
        if let Some(profile_id) = self.load_active_map()?.get(client_id).cloned() {
            if let Ok(profile) = self.read_profile(&profile_id) {
                let _ = self.capture_current_into(&profile, "恢复备份后同步账号");
            }
        }
        Ok(())
    }
}
