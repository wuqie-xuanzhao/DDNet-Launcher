//! 官方历史版本列表与安装进度视图模型。

use crate::official_releases::OfficialRelease;
use crate::service::events::PrepareStage;

use super::ToastTone;
use super::{ClientInstallation, UiCtx};
use crate::ui::backend_bridge::{AppSnapshot, BackendRequest};

/// 官方版本列表查询结果及其所属客户端。
pub(crate) type OfficialReleasesResult = (String, Result<Vec<OfficialRelease>, String>);

/// 官方历史版本安装进度视图模型。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OfficialProgressUi {
    /// 客户端标识。
    pub client_id: String,
    /// 目标版本号。
    pub version: String,
    /// 阶段。
    pub stage: PrepareStage,
    /// 进度 0..1。
    pub progress: f32,
    /// 状态文案。
    pub detail: String,
    /// 是否结束。
    pub done: bool,
}

impl UiCtx {
    /// 当前更新页选中的客户端记录。
    pub(crate) fn selected_updates_client(&self) -> Option<ClientInstallation> {
        let selected = self.updates_selected_client.get_untracked()?;
        self.snapshot
            .get_untracked()
            .clients
            .into_iter()
            .find(|client| client.id == selected)
    }

    /// 展开指定的更新页客户端分组。
    pub(crate) fn expand_updates_group(&self, client_id: &str) {
        let mut expanded = self.updates_expanded_clients.get_untracked();
        if expanded.iter().any(|id| id == client_id) {
            return;
        }
        expanded.push(client_id.to_string());
        self.updates_expanded_clients.set(expanded);
    }

    /// 切换更新页客户端分组的展开状态。
    pub(crate) fn toggle_updates_group(&self, client_id: &str) {
        let mut expanded = self.updates_expanded_clients.get_untracked();
        if let Some(index) = expanded.iter().position(|id| id == client_id) {
            expanded.remove(index);
        } else {
            expanded.push(client_id.to_string());
        }
        self.updates_expanded_clients.set(expanded);
    }

    /// 切换更新页选中的客户端并清空旧查询与检查状态。
    pub fn select_updates_client(&self, id: &str) {
        if self.official_installing.get_untracked().is_some() {
            self.notify(
                ToastTone::Info,
                "官方版本下载或安装进行中，请等待当前任务完成。".to_string(),
            );
            return;
        }
        let client_id = self
            .snapshot
            .get_untracked()
            .clients
            .iter()
            .find(|client| client.id == id)
            .map(|client| client.client_id.clone());
        let Some(client_id) = client_id else {
            return;
        };
        self.expand_updates_group(&client_id);
        if self.updates_selected_client.get_untracked().as_deref() == Some(id) {
            self.maybe_auto_load_official_releases();
            return;
        }
        self.updates_selected_client.set(Some(id.to_string()));
        self.update_result.set(None);
        self.update_checking.set(false);
        self.pending_update_target.set(None);
        self.official_releases.set(None);
        self.official_loading.set(None);
        self.official_expanded_notes.set(Vec::new());
        self.maybe_auto_load_official_releases();
    }

    /// 进入更新页或切换选中客户端时，自动加载官方客户端版本列表。
    pub(crate) fn maybe_auto_load_official_releases(&self) {
        if self.page.get_untracked() != super::Page::Updates {
            return;
        }
        if self.official_loading.get_untracked().is_some()
            || self.official_installing.get_untracked().is_some()
            || self.official_releases.get_untracked().is_some()
        {
            return;
        }
        let Some(client) = self.selected_updates_client() else {
            return;
        };
        if crate::official_releases::supports_official_version_history(&client.client_id) {
            self.load_official_releases();
        }
    }

    /// 保持配置页改名输入框与当前选中配置同步。
    pub(crate) fn sync_config_profile_rename(&self, snapshot: &AppSnapshot) {
        let selected_profile_id = self.config_profile_selected.get_untracked();
        let selected_client = self.config_profile_client.get_untracked();
        let selected_profile = selected_profile_id
            .as_deref()
            .and_then(|id| {
                snapshot
                    .config_profiles
                    .iter()
                    .find(|profile| profile.id == id)
            })
            .or_else(|| {
                snapshot
                    .config_profiles
                    .iter()
                    .find(|profile| profile.is_active && profile.client_id == selected_client)
            })
            .or_else(|| {
                snapshot
                    .config_profiles
                    .iter()
                    .find(|profile| profile.client_id == selected_client)
            });
        if let Some(profile) = selected_profile {
            if self.config_profile_rename_for.get_untracked().as_deref()
                != Some(profile.id.as_str())
            {
                self.config_profile_rename.set(profile.display_name.clone());
                self.config_profile_rename_for.set(Some(profile.id.clone()));
            }
        }
    }

    /// 请求加载当前选中客户端的官方历史版本。
    pub fn load_official_releases(&self) {
        if self.official_loading.get_untracked().is_some()
            || self.official_installing.get_untracked().is_some()
        {
            return;
        }
        let Some(client) = self.selected_updates_client() else {
            return;
        };
        if !crate::official_releases::supports_official_version_history(&client.client_id) {
            self.notify(
                ToastTone::Info,
                "官方历史版本仅支持 DDNet 与 Teeworlds。".to_string(),
            );
            return;
        }
        let client_id = client.client_id;
        self.official_loading.set(Some(client_id.clone()));
        self.official_releases.set(None);
        self.official_expanded_notes.set(Vec::new());
        self.request(BackendRequest::ListOfficialReleases { client_id });
    }

    /// 展开或收起指定官方版本的更新说明。
    pub fn toggle_official_notes(&self, version: &str) {
        let mut expanded = self.official_expanded_notes.get_untracked();
        if expanded.iter().any(|item| item == version) {
            expanded.retain(|item| item != version);
        } else {
            expanded.push(version.to_string());
        }
        self.official_expanded_notes.set(expanded);
    }

    /// 安装指定官方历史版本到受管实例目录。
    pub fn install_official_release(&self, version: &str) {
        self.install_official_release_with_activation(version, false);
    }

    /// 安装官方更新；若当前选中实例是默认实例，则安装后切换为默认。
    pub fn install_official_release_as_update(&self, version: &str) {
        let activate = self
            .selected_updates_client()
            .is_some_and(|client| client.is_default);
        self.install_official_release_with_activation(version, activate);
    }

    /// 安装指定官方版本，并可选在完成后切换为默认实例。
    pub fn install_official_release_with_activation(&self, version: &str, activate: bool) {
        if self.official_loading.get_untracked().is_some() {
            self.notify(ToastTone::Info, "正在获取版本列表，请稍候。".to_string());
            return;
        }
        if self.official_installing.get_untracked().is_some() {
            self.notify(
                ToastTone::Info,
                "已有官方版本下载或安装任务进行中。".to_string(),
            );
            return;
        }
        let Some(client) = self.selected_updates_client() else {
            return;
        };
        let client_id = client.client_id;
        if !crate::official_releases::supports_official_version_history(&client_id) {
            self.notify(
                ToastTone::Info,
                "官方历史版本仅支持 DDNet 与 Teeworlds。".to_string(),
            );
            return;
        }
        let version = version.to_string();
        self.official_progress.set(None);
        self.official_installing
            .set(Some((client_id.clone(), version.clone())));
        self.request(BackendRequest::InstallOfficialRelease {
            client_id,
            version,
            activate,
        });
    }
}
