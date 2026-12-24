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
    /// 导入一个已存在的客户端目录为本机版本实例。
    ///
    /// 只读取并登记，不移动、重命名或删除原目录。重复导入同一路径会更新原记录并保留
    /// 自定义名称、默认标记与启动探测状态。
    pub fn import_existing_client_instance(
        &self,
        install_dir: &str,
    ) -> Result<ClientInstallation, ManagerError> {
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
