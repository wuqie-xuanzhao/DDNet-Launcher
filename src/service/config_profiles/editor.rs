//! 配置账号的创建并使用、重命名与复制操作。

use super::{
    build_file_entries, now_rfc3339, read_profile_files, write_files_atomic, write_json_atomic,
    ConfigProfileStore,
};
use crate::error::ManagerError;
use crate::models::ConfigProfile;

impl ConfigProfileStore {
    /// 新建配置并立即设为当前生效配置；旧活动账号会先自动保存并备份。
    pub(crate) fn create_and_activate(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        let active = self.load_active_map()?;
        if let Some(active_id) = active.get(client_id) {
            if let Ok(old) = self.read_profile(active_id) {
                let _ = self.capture_current_into(&old, "新建配置前自动保存");
            }
        }
        let created = self.create_from_current(client_id, display_name)?;
        self.set_active(client_id, &created.id)?;
        let mut result = created;
        result.is_active = true;
        Ok(result)
    }

    /// 重命名配置账号，只修改启动器记录，不改动配置文件和玩家 ID。
    pub(crate) fn rename(
        &self,
        profile_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        let name = display_name.trim();
        if name.is_empty() {
            return Err(ManagerError::Internal("配置名称不能为空。".to_string()));
        }
        let mut profile = self.read_profile(profile_id)?;
        profile.display_name = name.to_string();
        profile.updated_at = now_rfc3339();
        let dir = self.profile_dir(&profile.client_id, &profile.id)?;
        write_json_atomic(&dir.join("profile.json"), &profile)?;
        Ok(profile)
    }

    /// 复制一个配置账号；复制不会自动切换当前配置。
    pub(crate) fn duplicate(
        &self,
        profile_id: &str,
        display_name: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        let source = self.read_profile(profile_id)?;
        let source_dir = self.profile_dir(&source.client_id, &source.id)?;
        let files = read_profile_files(&source_dir, &source.client_id, &source.file_entries)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "源配置没有可复制的文件。".to_string(),
            ));
        }
        let id = self.unique_profile_id(&source.client_id)?;
        let now = now_rfc3339();
        let name = display_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} 副本", source.display_name));
        let mut copy = ConfigProfile {
            schema_version: 2,
            id: id.clone(),
            client_id: source.client_id.clone(),
            display_name: name,
            identity_summary: source.identity_summary.clone(),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
            file_entries: build_file_entries(&source.client_id, &files)?,
            created_at: now.clone(),
            updated_at: now,
            is_active: false,
        };
        copy.identity_summary = super::parse_identity(&files);
        let dir = self.profile_dir(&copy.client_id, &id)?;
        write_files_atomic(&dir.join("files"), &copy.client_id, &files)?;
        write_json_atomic(&dir.join("profile.json"), &copy)?;
        Ok(copy)
    }
}
