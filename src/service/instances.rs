//! 已有客户端的实例识别与导入。
//!
//! 已有目录不移动、不覆盖；按目录内容识别客户端身份与版本后登记为版本实例。
//! 位于 `<data_root>/instances/<client_id>/<version>` 的目录视为 Manager 受管实例，
//! 其余目录视为外部/Steam/手动实例。

use super::Backend;
use crate::error::ManagerError;
use crate::models::{
    ClientHealth, ClientInstallSource, ClientInstallation, ClientProfileMode, ClientUpdatePolicy,
};
use std::path::Path;

impl Backend {
    /// 删除受管版本实例：移除登记并删除 `<data_root>/instances/<client>/<version>` 程序目录。
    ///
    /// 只允许删除受管实例，且拒绝删除默认实例或运行中的实例。配置方案、账号、
    /// 自动备份和安装历史位于其它目录，不会被删除。外部 / Steam 实例只能移除记录。
    pub fn delete_managed_client_instance(&self, id: &str) -> Result<(), ManagerError> {
        self.ensure_storage_idle()?;
        let client = self
            .registry
            .client_installation_by_id(id)?
            .ok_or_else(|| {
                ManagerError::NotFound(format!("client installation not found: {id}"))
            })?;
        if !client.manager_owned {
            return Err(ManagerError::Internal(
                "仅受管版本实例支持删除程序目录；外部或 Steam 实例请使用移除记录。".to_string(),
            ));
        }
        if client.is_default {
            return Err(ManagerError::Internal(
                "当前默认实例不能删除，请先把默认启动切换到其它实例。".to_string(),
            ));
        }
        let install_dir = Path::new(&client.install_dir);
        let executable = Path::new(&client.executable_path);
        if crate::process::is_install_dir_busy(install_dir)
            || (executable.is_file() && self.is_client_running(executable).unwrap_or(false))
        {
            return Err(ManagerError::Internal(
                "受管实例正在运行，请先关闭客户端后再删除。".to_string(),
            ));
        }

        if install_dir.exists() {
            let slot = managed_instance_slot(&self.data_root, install_dir).ok_or_else(|| {
                ManagerError::Internal("安装目录不属于受管实例目录布局，拒绝删除文件。".to_string())
            })?;
            if slot.0 != client.client_id
                || client
                    .version
                    .as_deref()
                    .is_some_and(|version| version != slot.1)
            {
                return Err(ManagerError::Internal(
                    "受管实例目录与登记记录不一致，拒绝删除文件。".to_string(),
                ));
            }
            let canonical_install = std::fs::canonicalize(install_dir).map_err(|error| {
                ManagerError::Internal(format!("解析受管实例目录失败：{error}"))
            })?;
            let canonical_instances = std::fs::canonicalize(self.data_root.join("instances"))
                .map_err(|error| {
                    ManagerError::Internal(format!("解析受管实例根目录失败：{error}"))
                })?;
            let expected = canonical_instances.join(&slot.0).join(&slot.1);
            if canonical_install != expected || !canonical_install.starts_with(&canonical_instances)
            {
                return Err(ManagerError::Internal(
                    "受管实例目录解析到非预期位置，拒绝删除文件。".to_string(),
                ));
            }
            std::fs::remove_dir_all(&canonical_install).map_err(|error| {
                ManagerError::Internal(format!("删除受管实例文件失败：{error}"))
            })?;
        }
        self.registry.remove_client_installation(id)
    }

    /// 导入一个已存在的客户端目录为本机版本实例。
    ///
    /// 只读取并登记，不移动、重命名或删除原目录。重复导入同一路径会更新原记录并保留
    /// 自定义名称、默认标记与启动探测状态。
    pub fn import_existing_client_instance(
        &self,
        install_dir: &str,
    ) -> Result<ClientInstallation, ManagerError> {
        self.ensure_storage_idle()?;
        let mut client = self.validate_client_dir(Path::new(install_dir))?;
        if client.health != ClientHealth::Ok {
            return Err(ManagerError::Internal(format!(
                "客户端目录结构不完整，无法导入：{:?}",
                client.health
            )));
        }
        classify_installation_instance(&self.data_root, &mut client)?;

        if let Some(existing) = self.registry.client_installation_by_id(&client.id)? {
            super::merge_existing_client_state(&mut client, &existing);
            client.is_default = existing.is_default;
        }

        self.registry.upsert_client_installation(&client)?;
        Ok(client)
    }

    /// 导入拖入的客户端目录或已识别的客户端可执行文件。
    ///
    /// 压缩包不会自动解压；其它未知文件也不会被当作客户端。只读取登记，
    /// 不移动或修改原目录。
    pub fn import_dropped_client_path(
        &self,
        path: &str,
    ) -> Result<ClientInstallation, ManagerError> {
        let path = Path::new(path.trim());
        if !path.exists() {
            return Err(ManagerError::NotFound(format!(
                "拖入的路径不存在：{}",
                path.display()
            )));
        }
        let install_dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            let extension = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase);
            if matches!(
                extension.as_deref(),
                Some(
                    "zip"
                        | "7z"
                        | "rar"
                        | "tar"
                        | "gz"
                        | "xz"
                        | "tgz"
                        | "tbz2"
                        | "bz2"
                        | "zst"
                        | "cab"
                )
            ) {
                return Err(ManagerError::Internal(
                    "暂不支持直接导入压缩包，请先解压后再拖入客户端目录。".to_string(),
                ));
            }
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let lower_name = file_name.to_ascii_lowercase();
            if lower_name.ends_with(".exe")
                && (lower_name.contains("setup") || lower_name.contains("install"))
            {
                return Err(ManagerError::Internal(
                    "这是安装器（setup.exe），不是可直接导入的客户端目录；请先运行安装器完成安装，再把安装后的客户端目录拖入。"
                        .to_string(),
                ));
            }
            if !crate::client_catalog::is_known_client_executable_name(file_name) {
                return Err(ManagerError::Internal(
                    "拖入的文件不是已识别的客户端可执行文件，请拖入客户端目录或 exe。".to_string(),
                ));
            }
            path.parent()
                .ok_or_else(|| ManagerError::Internal("无法解析可执行文件所在目录。".to_string()))?
                .to_path_buf()
        };
        self.import_existing_client_instance(&install_dir.to_string_lossy())
    }
}

/// 根据受管实例目录布局与目录识别结果填充实例字段。
///
/// `data_root/instances/<client_id>/<version>` 下且客户端身份一致的目录标记为
/// Manager 受管实例，其余目录保持外部/Steam/手动来源。当前阶段所有实例均使用
/// 客户端默认全局用户目录（`Shared`），后续 profile 隔离实现再切换为 `Isolated`。
pub(super) fn classify_installation_instance(
    data_root: &Path,
    client: &mut ClientInstallation,
) -> Result<(), ManagerError> {
    if let Some((managed_client, version)) =
        managed_instance_slot(data_root, Path::new(&client.install_dir))
    {
        if managed_client != client.client_id {
            return Err(ManagerError::Internal(format!(
                "受管实例目录客户端不一致：目录为 {managed_client}，实际识别为 {}",
                client.client_id
            )));
        }
        client.manager_owned = true;
        client.install_source = ClientInstallSource::Manager;
        client.update_policy = ClientUpdatePolicy::Notify;
        client.profile_mode = ClientProfileMode::Shared;
        client.version = Some(version);
    } else {
        client.manager_owned = false;
        client.update_policy = ClientUpdatePolicy::External;
        client.profile_mode = ClientProfileMode::Shared;
    }
    Ok(())
}

/// 判断目录是否位于 `<data_root>/instances/<client_id>/<version>` 这一固定层级。
fn managed_instance_slot(data_root: &Path, install_dir: &Path) -> Option<(String, String)> {
    let root = canonicalize_or_self(&data_root.join("instances"));
    let candidate = canonicalize_or_self(install_dir);
    let root = crate::client_scan::normalize_for_compare(&root);
    let candidate = crate::client_scan::normalize_for_compare(&candidate);
    let prefix = format!("{root}/");
    let rest = candidate.strip_prefix(&prefix)?;
    let mut parts = rest.split('/');
    let client = parts.next()?.trim();
    let version = parts.next()?.trim();
    if parts.next().is_some() || client.is_empty() || version.is_empty() {
        return None;
    }
    Some((client.to_string(), version.to_string()))
}

fn canonicalize_or_self(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
#[path = "../test/service_instances.rs"]
mod tests;
