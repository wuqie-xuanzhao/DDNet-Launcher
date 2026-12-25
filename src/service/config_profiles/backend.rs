//! 配置方案的后端服务入口与客户端运行状态检查。

use super::ConfigProfileStore;
use crate::error::ManagerError;
use crate::models::{ClientInstallation, ConfigBackupEntry, ConfigProfile};
use crate::service::Backend;
use std::path::Path;

impl Backend {
    fn config_profile_store(&self) -> Result<ConfigProfileStore, ManagerError> {
        let config_root = dirs::config_dir()
            .ok_or_else(|| ManagerError::Internal("无法解析系统配置目录。".to_string()))?;
        Ok(ConfigProfileStore::new(&self.data_root, &config_root))
    }

    /// 列出配置方案（账号式配置档案）；首次调用会自动识别现有客户端配置。
    ///
    /// Teeworlds 仅在本机登记了 Teeworlds 客户端时才自动识别配置，避免未安装时
    /// 在配置页生成不可见的隐藏方案；DDNet 兼容家族始终允许识别以防已有配置丢失。
    pub fn list_config_profiles(&self) -> Result<Vec<ConfigProfile>, ManagerError> {
        let store = self.config_profile_store()?;
        let has_teeworlds = self
            .registry
            .list_client_installations()?
            .iter()
            .any(|client| {
                crate::client_catalog::normalize_client_id(&client.client_id) == "teeworlds"
            });
        store.ensure_detected_profiles(has_teeworlds)?;
        store.list_profiles()
    }

    /// 把当前共享配置保存为新的配置方案，并自动备份当前配置。
    pub fn create_config_profile(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.config_profile_store()?
            .create_from_current(client_id, display_name)
    }

    /// 新建配置并立即设为当前生效配置；旧活动配置会先自动保存和备份。
    pub fn create_and_activate_config_profile(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        if self.client_running_for(client_id)? {
            return Err(ManagerError::Internal(
                "客户端正在运行，不能新建并切换配置。".to_string(),
            ));
        }
        self.config_profile_store()?
            .create_and_activate(client_id, display_name)
    }

    /// 重命名配置；只改启动器记录，不修改客户端设置或玩家 ID。
    pub fn rename_config_profile(
        &self,
        profile_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.config_profile_store()?
            .rename(profile_id, display_name)
    }

    /// 复制配置；复制后不会自动切换，输出配置名称可用参数覆盖。
    pub fn duplicate_config_profile(
        &self,
        profile_id: &str,
        display_name: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        self.config_profile_store()?
            .duplicate(profile_id, display_name)
    }

    /// 把当前共享配置保存到指定方案。
    pub fn save_current_config_profile(
        &self,
        profile_id: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.config_profile_store()?.save_current(profile_id)
    }

    /// 应用配置方案到共享配置目录；客户端运行时拒绝切换。
    pub fn apply_config_profile(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        let profile = self
            .config_profile_store()?
            .list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| ManagerError::NotFound(format!("配置方案不存在：{profile_id}")))?;
        if self.client_running_for(&profile.client_id)? {
            return Err(ManagerError::Internal(
                "客户端正在运行，不能切换配置方案。".to_string(),
            ));
        }
        self.config_profile_store()?.apply(profile_id)
    }

    /// 删除非活动配置方案，并自动解除版本实例的默认配置绑定。
    pub fn delete_config_profile(&self, profile_id: &str) -> Result<(), ManagerError> {
        let store = self.config_profile_store()?;
        let profile = store
            .list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| ManagerError::NotFound(format!("配置方案不存在：{profile_id}")))?;
        if profile.is_active {
            return Err(ManagerError::Internal(
                "当前生效的配置方案不能删除，请先切换到其它方案。".to_string(),
            ));
        }
        let bound: Vec<ClientInstallation> = self
            .registry
            .list_client_installations()?
            .into_iter()
            .filter(|client| client.config_profile_id.as_deref() == Some(profile_id))
            .collect();
        for mut client in bound.clone() {
            client.config_profile_id = None;
            self.registry.upsert_client_installation(&client)?;
        }
        if let Err(error) = store.delete(profile_id) {
            // 删除文件失败时恢复原绑定，避免留下不一致状态。
            for client in bound {
                let _ = self.registry.upsert_client_installation(&client);
            }
            return Err(error);
        }
        Ok(())
    }

    /// 列出指定客户端最近的自动配置备份。
    pub fn list_config_backups(
        &self,
        client_id: &str,
    ) -> Result<Vec<ConfigBackupEntry>, ManagerError> {
        self.config_profile_store()?.list_backups(client_id)
    }

    /// 导出配置方案为 zip 配置包。
    pub fn export_config_profile(
        &self,
        profile_id: &str,
        output_path: Option<&str>,
    ) -> Result<String, ManagerError> {
        self.config_profile_store()?
            .export_profile(profile_id, output_path)
    }

    /// 从 zip 配置包导入为新配置方案；不自动应用。
    pub fn import_config_profile(
        &self,
        archive_path: &str,
        display_name: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        self.config_profile_store()?
            .import_profile(archive_path, display_name)
    }

    /// 恢复一份自动配置备份到共享配置目录；客户端运行时拒绝恢复。
    pub fn restore_config_backup(
        &self,
        client_id: &str,
        backup_id: &str,
    ) -> Result<(), ManagerError> {
        if self.client_running_for(client_id)? {
            return Err(ManagerError::Internal(
                "客户端正在运行，不能恢复配置备份。".to_string(),
            ));
        }
        self.config_profile_store()?
            .restore_backup(client_id, backup_id)
    }

    /// 为版本实例绑定默认配置账号；`None` 表示沿用当前活动账号。
    pub fn set_client_config_profile(
        &self,
        installation_id: &str,
        profile_id: Option<&str>,
    ) -> Result<ClientInstallation, ManagerError> {
        let mut client = self
            .registry
            .client_installation_by_id(installation_id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {installation_id}"))
            })?;
        if let Some(profile_id) = profile_id {
            let family = profile_family_for_client(&client.client_id);
            let profile = self
                .config_profile_store()?
                .list_profiles()?
                .into_iter()
                .find(|profile| profile.id == profile_id)
                .ok_or_else(|| ManagerError::NotFound(format!("配置账号不存在：{profile_id}")))?;
            if profile.client_id != family {
                return Err(ManagerError::Internal(
                    "配置账号类型与客户端实例不匹配。".to_string(),
                ));
            }
        }
        client.config_profile_id = profile_id.map(str::to_string);
        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 启动实例前应用其绑定的默认配置账号。
    pub(crate) fn prepare_config_profile_for_launch(
        &self,
        installation: Option<&ClientInstallation>,
    ) -> Result<(), ManagerError> {
        let Some(profile_id) = installation.and_then(|client| client.config_profile_id.clone())
        else {
            return Ok(());
        };
        let store = self.config_profile_store()?;
        let profile = store
            .list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| ManagerError::NotFound(format!("绑定的配置账号不存在：{profile_id}")))?;
        if profile.is_active {
            return Ok(());
        }
        if self.client_running_for(&profile.client_id)? {
            return Err(ManagerError::Internal(
                "同客户端已有实例正在运行，不能切换共享配置账号。".to_string(),
            ));
        }
        store.apply(&profile_id)?;
        Ok(())
    }

    /// 客户端退出或切换前，把当前共享配置自动回写到活动方案。
    pub fn sync_active_config_profile(
        &self,
        client_id: &str,
    ) -> Result<Option<ConfigProfile>, ManagerError> {
        self.config_profile_store()?.sync_active(client_id)
    }

    /// 判断某客户端是否有已登记实例正在运行。
    pub(crate) fn client_running_for(&self, client_id: &str) -> Result<bool, ManagerError> {
        let installations = self.registry.list_client_installations()?;
        for client in installations
            .iter()
            .filter(|client| profile_family_for_client(&client.client_id) == client_id)
        {
            let executable = Path::new(&client.executable_path);
            // 已删除或移动的旧安装记录不能阻断配置操作，按“未运行”处理。
            if executable.is_file() && self.is_client_running(executable).unwrap_or(false) {
                return Ok(true);
            }
        }
        Ok(crate::process::is_known_client_process_running(client_id))
    }

    /// 根据安装记录 ID 回写其客户端活动方案。
    pub(crate) fn sync_active_config_for_installation(&self, installation_id: &str) {
        let Ok(Some(installation)) = self.registry.client_installation_by_id(installation_id)
        else {
            return;
        };
        let client_id = profile_family_for_client(&installation.client_id);
        if let Err(error) = self.sync_active_config_profile(client_id) {
            eprintln!("failed to sync active config profile after exit: {error}");
        }
    }
}

/// 将客户端实例映射到配置账号所属客户端家族。
fn profile_family_for_client(client_id: &str) -> &'static str {
    match crate::client_catalog::normalize_client_id(client_id) {
        "teeworlds" => "teeworlds",
        _ => "ddnet",
    }
}
