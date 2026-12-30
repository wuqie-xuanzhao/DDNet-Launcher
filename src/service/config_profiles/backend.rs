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
        let mut portable_roots = std::collections::BTreeMap::new();
        if let Ok(installations) = self.registry.list_client_installations() {
            for installation in installations {
                let family = profile_family_for_client(&installation.client_id);
                if portable_roots.contains_key(family) {
                    continue;
                }
                if let Some(root) = resolve_portable_config_root(
                    Path::new(&installation.install_dir),
                    &config_root,
                    family,
                ) {
                    portable_roots.insert(family.to_string(), root);
                }
            }
        }
        Ok(ConfigProfileStore::new(&self.data_root, &config_root)
            .with_portable_roots(portable_roots))
    }

    /// 返回配置页展示用的真实配置根路径（client_id, 路径）。
    pub fn config_profile_roots(&self) -> Result<Vec<(String, String)>, ManagerError> {
        let store = self.config_profile_store()?;
        let mut roots = Vec::new();
        for client_id in ["ddnet", "qmclient", "teeworlds"] {
            let path = store.config_dir(client_id)?;
            roots.push((
                client_id.to_string(),
                crate::paths::normalize_path_text(&path),
            ));
        }
        Ok(roots)
    }

    /// 列出配置方案（账号式配置档案）；首次调用会自动识别现有客户端配置。
    ///
    /// Teeworlds / QmClient 仅在本机登记了对应客户端时才自动识别配置，避免未安装时
    /// 在配置页生成不可见的隐藏方案；DDNet 兼容家族始终允许识别以防已有配置丢失。
    pub fn list_config_profiles(&self) -> Result<Vec<ConfigProfile>, ManagerError> {
        let store = self.config_profile_store()?;
        // 存储维护期间只做只读列举，禁止自动识别回写配置目录；避免快照刷新被清空或与恢复竞争。
        if self.ensure_storage_idle().is_err() {
            return store.list_profiles();
        }
        let installations = self.registry.list_client_installations()?;
        let has_teeworlds = installations.iter().any(|client| {
            crate::client_catalog::normalize_client_id(&client.client_id) == "teeworlds"
        });
        let has_qmclient = installations.iter().any(|client| {
            crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient"
        });
        store.ensure_detected_profiles_with_clients(has_teeworlds, has_qmclient)?;
        store.list_profiles()
    }

    /// 把当前共享配置保存为新的配置方案，并自动备份当前配置。
    pub fn create_config_profile(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .create_from_current(client_id, display_name)
    }

    /// 新建配置并立即设为当前生效配置；旧活动配置会先自动保存和备份。
    pub fn create_and_activate_config_profile(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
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
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .rename(profile_id, display_name)
    }

    /// 复制配置；复制后不会自动切换，输出配置名称可用参数覆盖。
    pub fn duplicate_config_profile(
        &self,
        profile_id: &str,
        display_name: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .duplicate(profile_id, display_name)
    }

    /// 把当前共享配置保存到指定方案。
    pub fn save_current_config_profile(
        &self,
        profile_id: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?.save_current(profile_id)
    }

    /// 应用配置方案到共享配置目录；客户端运行时拒绝切换。
    ///
    /// 默认不写入 `machine_local` 文件，跨机保存的本机标识不会覆盖当前机器。
    pub fn apply_config_profile(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        self.apply_config_profile_with_options(profile_id, false)
    }

    /// 按是否显式确认包含机器本地文件来应用配置方案。
    pub fn apply_config_profile_with_options(
        &self,
        profile_id: &str,
        include_machine_local: bool,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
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
        self.config_profile_store()?
            .apply_with_options(profile_id, include_machine_local)
    }

    /// 删除非活动配置方案。
    ///
    /// 配置方案与版本实例解耦：实例不持有配置引用，删除只处理方案文件与活动状态。
    pub fn delete_config_profile(&self, profile_id: &str) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?.delete(profile_id)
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
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .export_profile(profile_id, output_path)
    }

    /// 从 zip 配置包导入为新配置方案；不自动应用。
    pub fn import_config_profile(
        &self,
        archive_path: &str,
        display_name: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .import_profile(archive_path, display_name)
    }

    /// 恢复一份自动配置备份到共享配置目录；客户端运行时拒绝恢复。
    pub fn restore_config_backup(
        &self,
        client_id: &str,
        backup_id: &str,
    ) -> Result<(), ManagerError> {
        self.restore_config_backup_with_options(client_id, backup_id, false)
    }

    /// 按是否显式确认包含机器本地文件来恢复配置备份。
    pub fn restore_config_backup_with_options(
        &self,
        client_id: &str,
        backup_id: &str,
        include_machine_local: bool,
    ) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        if self.client_running_for(client_id)? {
            return Err(ManagerError::Internal(
                "客户端正在运行，不能恢复配置备份。".to_string(),
            ));
        }
        self.config_profile_store()?.restore_backup_with_options(
            client_id,
            backup_id,
            include_machine_local,
        )
    }

    /// 根据启动设置中的临时脚本与恢复选项准备或清理启动前配置快照。
    pub(crate) fn prepare_temp_session_for_launch_options(
        &self,
        installation: &ClientInstallation,
        options: &crate::models::LaunchOptions,
    ) -> Result<(), ManagerError> {
        let has_temp_script = options
            .session_config_script
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        self.prepare_temp_session_for_launch(installation, options, has_temp_script)
    }

    /// 根据临时脚本与恢复选项准备或清理启动前配置快照。
    pub(crate) fn prepare_temp_session_for_launch(
        &self,
        installation: &ClientInstallation,
        options: &crate::models::LaunchOptions,
        has_temp_script: bool,
    ) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        if has_temp_script && options.restore_snapshot_after_exit {
            self.save_temp_session_snapshot(installation)?;
        } else {
            let _ = self.clear_temp_session_snapshot(&installation.id);
        }
        Ok(())
    }

    /// 保存临时脚本启动前的共享配置快照。
    pub(crate) fn save_temp_session_snapshot(
        &self,
        installation: &ClientInstallation,
    ) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        let family = profile_family_for_client(&installation.client_id);
        self.config_profile_store()?
            .save_session_snapshot(family, &installation.id)
    }

    /// 清理指定安装记录的临时会话快照。
    pub(crate) fn clear_temp_session_snapshot(
        &self,
        installation_id: &str,
    ) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .clear_session_snapshot(installation_id)
    }

    /// 临时脚本会话退出后恢复启动前快照并同步活动方案。
    pub(crate) fn restore_temp_session_snapshot(
        &self,
        installation_id: &str,
    ) -> Result<bool, ManagerError> {
        self.ensure_storage_idle()?;
        self.config_profile_store()?
            .restore_session_snapshot(installation_id)
    }

    /// 启动前按调用方显式选择的配置方案切换；未选择时沿用当前活动配置。
    pub(crate) fn prepare_config_profile_for_launch(
        &self,
        installation: Option<&ClientInstallation>,
        profile_id: Option<&str>,
    ) -> Result<(), ManagerError> {
        let Some(profile_id) = profile_id else {
            return Ok(());
        };
        self.ensure_storage_idle()?;
        let Some(installation) = installation else {
            return Err(ManagerError::Internal(
                "无法识别待启动的客户端实例，不能应用所选配置方案。".to_string(),
            ));
        };
        let store = self.config_profile_store()?;
        let profile = store
            .list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| ManagerError::NotFound(format!("配置方案不存在：{profile_id}")))?;
        if profile_family_for_client(&installation.client_id) != profile.client_id {
            return Err(ManagerError::Internal(
                "配置方案与客户端类型不匹配，拒绝应用。".to_string(),
            ));
        }
        if profile.is_active {
            return Ok(());
        }
        if self.client_running_for(&profile.client_id)? {
            return Err(ManagerError::Internal(
                "同客户端已有实例正在运行，不能切换共享配置方案。".to_string(),
            ));
        }
        // 启动前快速切换默认跳过机器本地文件，避免静默覆盖本机机器标识。
        store.apply_with_options(profile_id, false)?;
        Ok(())
    }

    /// 客户端退出或切换前，把当前共享配置自动回写到活动方案。
    pub fn sync_active_config_profile(
        &self,
        client_id: &str,
    ) -> Result<Option<ConfigProfile>, ManagerError> {
        self.ensure_storage_idle()?;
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
            log::error!("failed to sync active config profile after exit: {error}");
        }
    }
}

/// 只读解析便携安装的配置根：优先 `storage.cfg` 第一条 `add_path`，否则探测
/// `<install_dir>/profile`；普通安装无 `profile` 时返回 `None` 沿用系统配置根。
fn resolve_portable_config_root(
    install_dir: &Path,
    config_root: &Path,
    family: &str,
) -> Option<std::path::PathBuf> {
    if !install_dir.is_dir() {
        return None;
    }
    let storage_path = install_dir.join("storage.cfg");
    if let Ok(text) = std::fs::read_to_string(&storage_path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(rest) = line.strip_prefix("add_path") else {
                continue;
            };
            let token = rest.trim();
            if token.is_empty() {
                continue;
            }
            let resolved = token
                .replace("$EXEDIR", &install_dir.to_string_lossy())
                .replace("$CURRENTDIR", &install_dir.to_string_lossy())
                .replace(
                    "$USERDIR",
                    &config_root
                        .join(match family {
                            "teeworlds" => "Teeworlds",
                            _ => "DDNet",
                        })
                        .to_string_lossy(),
                )
                .replace("$DATADIR", &install_dir.join("data").to_string_lossy());
            let path = Path::new(&resolved);
            let candidate = if path.is_absolute() {
                path.to_path_buf()
            } else {
                install_dir.join(path)
            };
            if candidate.is_dir() {
                return Some(candidate);
            }
            break;
        }
    }
    let profile = install_dir.join("profile");
    profile.is_dir().then_some(profile)
}

/// 将客户端实例映射到配置账号所属客户端家族。
fn profile_family_for_client(client_id: &str) -> &'static str {
    match crate::client_catalog::normalize_client_id(client_id) {
        "qmclient" => "qmclient",
        "teeworlds" => "teeworlds",
        _ => "ddnet",
    }
}
