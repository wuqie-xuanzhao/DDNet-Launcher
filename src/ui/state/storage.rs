//! 设置页「存储与备份」相关的 UI 运行时状态与操作入口。

use crate::paths;
use crate::service::StorageCategoryKind;
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::settings::SettingsSection;
use crate::ui::state::{Page, ToastTone, UiCtx};

/// 存储与备份操作类型，用于按钮禁用与加载文案。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StorageBusy {
    /// 正在读取存储概览。
    Load,
    /// 正在创建备份。
    Backup,
    /// 正在恢复备份。
    Restore,
    /// 正在删除备份。
    Delete,
    /// 正在校验全部备份的可用性。
    VerifyBackups,
    /// 正在清理过期缓存。
    ClearCache,
}

/// 进入设置页时若停留在存储分区则刷新概览。
pub(super) fn on_page_enter(ctx: &UiCtx, page: Page) {
    if page == Page::Settings && ctx.settings_section.get_untracked() == SettingsSection::Storage {
        ctx.load_storage();
    }
    if page == Page::Updates {
        ctx.maybe_auto_load_official_releases();
        crate::ui::app::maybe_auto_check_scheduled_update(ctx);
    }
}

impl UiCtx {
    /// 当前生效的备份仓库目录；未自定义时回落到数据根目录下的 `backups`。
    pub fn backup_dir(&self) -> String {
        self.launcher
            .get_untracked()
            .backup_dir
            .map(|dir| dir.trim().to_string())
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| paths::normalize_path_text(&paths::default_backup_dir()))
    }

    /// 读取存储概览；已有存储操作进行中时忽略重复请求。
    pub fn load_storage(&self) {
        if self.storage_busy.get_untracked().is_some() {
            return;
        }
        self.storage_busy.set(Some(StorageBusy::Load));
        self.storage_error.set(None);
        if !self.request(BackendRequest::LoadStorage {
            backup_dir: self.backup_dir(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 创建一份当前数据的本地备份。
    pub fn create_backup(&self) {
        if self.storage_busy.get_untracked().is_some() {
            return;
        }
        self.storage_busy.set(Some(StorageBusy::Backup));
        self.storage_error.set(None);
        if !self.request(BackendRequest::CreateBackup {
            backup_dir: self.backup_dir(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 清理超过保留期的下载缓存文件。
    pub fn clear_expired_cache(&self) {
        if self.storage_busy.get_untracked().is_some() {
            return;
        }
        self.storage_busy.set(Some(StorageBusy::ClearCache));
        self.storage_error.set(None);
        if !self.request(BackendRequest::ClearExpiredCache {
            backup_dir: self.backup_dir(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 校验备份仓库内全部有效备份是否可恢复。
    pub fn verify_backups(&self) {
        if self.storage_busy.get_untracked().is_some() {
            return;
        }
        self.storage_busy.set(Some(StorageBusy::VerifyBackups));
        self.storage_error.set(None);
        if !self.request(BackendRequest::VerifyBackups {
            backup_dir: self.backup_dir(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 请求从指定备份恢复数据。
    pub fn request_restore_backup(&self, backup_id: &str) {
        if self.storage_busy.get_untracked().is_some() {
            self.notify(ToastTone::Info, "已有存储操作进行中，请稍候。".to_string());
            return;
        }
        self.storage_busy.set(Some(StorageBusy::Restore));
        self.storage_error.set(None);
        if !self.request(BackendRequest::RestoreBackup {
            backup_dir: self.backup_dir(),
            backup_id: backup_id.to_string(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 请求删除指定备份目录。
    pub fn request_delete_backup(&self, backup_id: &str) {
        if self.storage_busy.get_untracked().is_some() {
            self.notify(ToastTone::Info, "已有存储操作进行中，请稍候。".to_string());
            return;
        }
        self.storage_busy.set(Some(StorageBusy::Delete));
        self.storage_error.set(None);
        if !self.request(BackendRequest::DeleteBackup {
            backup_dir: self.backup_dir(),
            backup_id: backup_id.to_string(),
        }) {
            self.storage_busy.set(None);
        }
    }

    /// 通过系统文件夹选择器更改备份仓库位置并立即刷新存储概览。
    pub fn pick_backup_directory(&self) {
        if self.picking_directory.get_untracked() || self.storage_busy.get_untracked().is_some() {
            return;
        }
        let current = self.backup_dir();
        let Some(path) = self.pick_existing_directory(&current, "选择备份文件夹") else {
            return;
        };
        let normalized = path.replace('\\', "/");
        let default_dir = paths::normalize_path_text(&paths::default_backup_dir());
        let stored = if normalized.eq_ignore_ascii_case(&default_dir) {
            None
        } else {
            Some(normalized)
        };
        self.update_launcher(|state| state.backup_dir = stored);
        self.load_storage();
    }

    /// 恢复默认备份仓库位置并刷新存储概览。
    pub fn reset_backup_directory(&self) {
        if self.storage_busy.get_untracked().is_some() {
            return;
        }
        self.update_launcher(|state| state.backup_dir = None);
        self.load_storage();
    }

    /// 切换存储分析某个分类的展开状态。
    pub fn toggle_storage_analysis_category(&self, kind: StorageCategoryKind) {
        self.storage_analysis_expanded.update(|expanded| {
            if let Some(index) = expanded.iter().position(|item| *item == kind) {
                expanded.remove(index);
            } else {
                expanded.push(kind);
            }
        });
    }

    /// 切换存储分析统计说明的展开状态。
    pub fn toggle_storage_analysis_notes(&self) {
        let open = self.storage_analysis_notes_open.get_untracked();
        self.storage_analysis_notes_open.set(!open);
    }
}
