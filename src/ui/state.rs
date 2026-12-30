//! UI 运行时状态、上下文与表单草稿。

use super::backend_bridge::{
    spawn_backend_worker, AppSnapshot, BackendEvent, BackendRequest, UpsertClientTarget,
};
use super::settings::SettingsSection;
use crate::models::SteamOverrideInspection;
use crate::models::{ClientInstallation, ClientUpdateCheck, DownloadJob, InstallHistoryRecord};
use crate::onboarding::LauncherState;
use crate::paths;
use crate::service::events::{PrepareProgress, PrepareStage, ScanProgress};
use crate::service::{BackupEntry, StorageCategoryKind, StorageOverview};
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

mod drop;
mod motion;
mod official;
mod playtime;
mod settings_draft;
mod storage;
pub(crate) use official::{OfficialProgressUi, OfficialReleasesResult};
pub(crate) use settings_draft::SettingsDraft;
pub(crate) use storage::StorageBusy;

/// 顶层阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UiPhase {
    /// 首次运行引导。
    Onboarding,
    /// 主界面。
    Main,
    /// 后端初始化失败。
    Fatal,
}

thread_local! {
    /// 当前 UI 线程的活动上下文，供托盘退出等无 ctx 入口播放出场动画。
    static ACTIVE_CTX: RefCell<Option<UiCtx>> = const { RefCell::new(None) };
}

/// 注册当前 UI 上下文，供托盘等入口触发退出动画。
pub(crate) fn register_active_ctx(ctx: UiCtx) {
    ACTIVE_CTX.with(|slot| *slot.borrow_mut() = Some(ctx));
}

/// 播放退出动画后退出应用；没有活动上下文时直接退出。
pub(crate) fn quit_active_app() {
    let ctx = ACTIVE_CTX.with(|slot| slot.borrow().clone());
    if let Some(ctx) = ctx {
        ctx.quit_with_animation();
    } else {
        super::window_ops::quit_app();
    }
}

/// 从托盘或任务栏恢复主窗口；隐藏/最小化时播放展开动画。
pub(crate) fn show_active_window() {
    let ctx = ACTIVE_CTX.with(|slot| slot.borrow().clone());
    if let Some(ctx) = ctx {
        ctx.restore_window();
    } else {
        super::window_ops::show_main_window();
    }
}

/// 主界面页面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// 启动页。
    Home,
    /// 客户端管理。
    Clients,
    /// 账号式配置方案管理。
    Accounts,
    /// 更新与下载。
    Updates,
    /// 设置。
    Settings,
}

/// 提示条语气。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToastTone {
    /// 普通信息。
    Info,
    /// 成功。
    Success,
    /// 错误。
    Error,
}

/// 顶部提示条数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Toast {
    /// 提示文案。
    pub message: String,
    /// 语气。
    pub tone: ToastTone,
}

/// 扫描进度视图模型。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScanUi {
    /// 是否正在扫描。
    pub running: bool,
    /// 当前阶段。
    pub phase: Option<crate::service::events::ScanPhase>,
    /// 当前扫描根目录。
    pub root: String,
    /// 累计发现候选数。
    pub found: usize,
    /// 累计扫描记录数。
    pub scanned: usize,
    /// 最近一条状态说明。
    pub note: String,
}

impl Default for ScanUi {
    fn default() -> Self {
        Self {
            running: false,
            phase: None,
            root: String::new(),
            found: 0,
            scanned: 0,
            note: "尚未开始扫描。".to_string(),
        }
    }
}

/// 首次准备进度的视图模型（可比较）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PrepareUi {
    /// 阶段。
    pub stage: PrepareStage,
    /// 真实进度 0..1。
    pub progress: f32,
    /// 状态文案。
    pub detail: String,
    /// 是否结束。
    pub done: bool,
    /// 是否取消。
    pub canceled: bool,
    /// 错误文案。
    pub error: Option<String>,
    /// 成功后是否拿到客户端记录。
    pub client_ready: bool,
    /// 成功后的客户端记录。
    pub client: Option<ClientInstallation>,
}

impl From<PrepareProgress> for PrepareUi {
    fn from(progress: PrepareProgress) -> Self {
        Self {
            stage: progress.stage,
            progress: progress.progress,
            detail: progress.detail,
            done: progress.done,
            canceled: progress.canceled,
            error: progress.error,
            client_ready: progress.client.is_some(),
            client: progress.client,
        }
    }
}

/// 磁盘探测视图模型。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DiskUi {
    /// 剩余空间字节数。
    pub free_bytes: u64,
    /// 总空间字节数。
    pub total_bytes: u64,
    /// 是否 SSD。
    pub is_ssd: Option<bool>,
    /// 挂载点。
    pub mount_point: String,
}

/// 启动器自更新结果视图模型。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AppUpdateUi {
    /// 当前版本。
    pub current_version: String,
    /// 最新版本。
    pub latest_version: String,
    /// 是否有更新。
    pub has_update: bool,
    /// 发布页地址。
    pub release_url: String,
    /// 更新说明。
    pub release_notes: Option<String>,
}

/// Locate 页分页。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LocateTab {
    /// 下载最新官方 DDNet。
    Download,
    /// 使用已有目录。
    Existing,
    /// 稍后再处理。
    Later,
}

/// UI 上下文：所有信号与后端请求入口。
#[derive(Clone)]
pub(crate) struct UiCtx {
    /// 后端请求发送端。
    pub tx: Sender<BackendRequest>,
    /// 顶层阶段。
    pub phase: Signal<UiPhase>,
    /// 当前主页面。
    pub page: Signal<Page>,
    /// 后端快照。
    pub snapshot: Signal<AppSnapshot>,
    /// 分钟时钟代次；每跨过一分钟递增，驱动启动台日期短句与相对时间重绘。
    pub clock_tick: Signal<u64>,
    /// 启动器持久状态。
    pub launcher: Signal<LauncherState>,
    /// 顶部提示条。
    pub toast: Signal<Option<Toast>>,
    /// 提示条创建时间。
    pub toast_at: Stored<Option<Instant>>,
    /// 扫描进度。
    pub scan: Signal<ScanUi>,
    /// 首次准备进度。
    pub prepare: Signal<Option<PrepareUi>>,
    /// 当前下载任务。
    pub download: Signal<Option<DownloadJob>>,
    /// 是否正在请求后端创建下载任务（防止重复点击）。
    pub download_starting: Signal<bool>,
    /// 客户端更新检查结果。
    pub update_result: Signal<Option<Result<ClientUpdateCheck, String>>>,
    /// 是否正在检查客户端更新。
    pub update_checking: Signal<bool>,
    /// 启动器更新检查结果。
    pub app_update: Signal<Option<Result<AppUpdateUi, String>>>,
    /// 是否正在检查启动器更新。
    pub app_update_checking: Signal<bool>,
    /// 是否由当前界面会话发起了“安装并重启”请求。
    pub app_update_apply_pending: Signal<bool>,
    /// 目录校验结果（Locate 页）。
    pub validate_result: Signal<Option<Result<ClientInstallation, String>>>,
    /// 是否正在校验目录。
    pub validating: Signal<bool>,
    /// 正在保存的 UpsertClient 请求来源。
    pub upsert_pending: Signal<Option<UpsertClientTarget>>,
    /// 是否正在保存设置。
    pub settings_saving: Signal<bool>,
    /// 当前更新检查对应的 (默认客户端安装 ID, 渠道)。
    pub pending_update_target: Signal<Option<(String, String)>>,
    /// 客户端更新检查请求序号。
    pub client_update_seq: Stored<u64>,
    /// 更新页当前选中的客户端安装记录 ID。
    pub updates_selected_client: Signal<Option<String>>,
    /// 更新页左侧已展开的客户端分组（按 client_id）。
    pub updates_expanded_clients: Signal<Vec<String>>,
    /// 客户端管理页已折叠的客户端分组（按 client_id），默认全部展开。
    pub clients_collapsed_groups: Signal<Vec<String>>,
    /// 客户端管理页是否正处于文件拖入提示状态。
    pub clients_drag_hover: Signal<bool>,
    /// 主窗口隐藏到托盘或最小化时进入后台轻量模式。
    pub background_lightweight: Signal<bool>,
    /// 最近一次官方版本列表结果及其所属客户端。
    pub official_releases: Signal<Option<OfficialReleasesResult>>,
    /// 正在加载版本列表的客户端。
    pub official_loading: Signal<Option<String>>,
    /// 正在安装的官方版本：(client_id, version)。
    pub official_installing: Signal<Option<(String, String)>>,
    /// 官方版本安装进度。
    pub official_progress: Signal<Option<OfficialProgressUi>>,
    /// 已展开更新说明的官方版本号。
    pub official_expanded_notes: Signal<Vec<String>>,
    /// 最近一次下载校验进度：(客户端安装 ID, 已读字节, 总字节)。
    pub verify_progress: Signal<Option<(String, u64, u64)>>,
    /// 最近一次磁盘探测结果。
    pub disk_info: Signal<Option<DiskUi>>,
    /// 设置草稿。
    pub settings_draft: Signal<SettingsDraft>,
    /// 设置草稿是否有未保存修改。
    pub settings_dirty: Signal<bool>,
    /// 设置页左侧当前选中的分区。
    pub settings_section: Signal<SettingsSection>,
    /// 设置页左侧分类搜索关键字。
    pub settings_search: Signal<String>,
    /// 存储与备份概览；未加载时为 `None`。
    pub storage: Signal<Option<StorageOverview>>,
    /// 当前进行中的存储操作。
    pub storage_busy: Signal<Option<StorageBusy>>,
    /// 最近一次存储操作的持久错误提示。
    pub storage_error: Signal<Option<String>>,
    /// 存储分析中已展开明细的分类。
    pub storage_analysis_expanded: Signal<Vec<StorageCategoryKind>>,
    /// 存储分析的统计说明是否展开。
    pub storage_analysis_notes_open: Signal<bool>,
    /// 待确认恢复的备份。
    pub confirm_restore_backup: Signal<Option<BackupEntry>>,
    /// 配置方案敏感操作确认。
    pub config_confirm: Signal<Option<crate::ui::config_confirm::ConfigConfirm>>,
    /// 待确认删除的备份。
    pub confirm_delete_backup: Signal<Option<BackupEntry>>,
    /// 是否正在执行启动动作。
    pub launching: Signal<bool>,
    /// 游玩历史当前展示月份（`YYYY-MM`，空串表示跟随当前月）。
    pub playtime_month: Signal<String>,
    /// 游玩历史当前选中日期（`YYYY-MM-DD`，空串表示跟随今天）。
    pub playtime_selected_day: Signal<String>,
    /// 后端致命错误信息。
    pub fatal: Signal<Option<String>>,
    /// 关闭确认弹窗。
    pub close_confirm: Signal<bool>,
    /// 是否显示添加客户端弹窗。
    pub show_add_dialog: Signal<bool>,
    /// 是否显示主页实例选择弹窗。
    pub show_instance_picker: Signal<bool>,
    /// 主页实例选择弹窗搜索词。
    pub instance_picker_query: Signal<String>,
    /// 待移除的客户端。
    pub confirm_remove: Signal<Option<ClientInstallation>>,
    /// 启动前选择配置方案的客户端实例。
    pub launch_profile_target: Signal<Option<ClientInstallation>>,
    /// 待回滚的安装历史。
    pub confirm_rollback: Signal<Option<InstallHistoryRecord>>,
    /// 添加客户端弹窗路径输入。
    pub add_dialog_path: Signal<String>,
    /// 添加客户端弹窗自定义名称输入。
    pub add_dialog_name: Signal<String>,
    /// 添加客户端弹窗是否设为默认。
    pub add_dialog_default: Signal<bool>,
    /// 是否正在打开文件夹选择对话框。
    pub picking_directory: Signal<bool>,
    /// 待重命名的客户端。
    pub rename_target: Signal<Option<ClientInstallation>>,
    /// 重命名弹窗名称输入。
    pub rename_name: Signal<String>,
    /// 待编辑高级启动设置的客户端。
    pub launch_options_target: Signal<Option<ClientInstallation>>,
    /// 高级启动设置：每行一个参数。
    pub launch_options_arguments: Signal<String>,
    /// 高级启动设置：每行一个 KEY=VALUE 环境变量。
    pub launch_options_env: Signal<String>,
    /// 高级启动设置：工作目录。
    pub launch_options_working_dir: Signal<String>,
    /// 高级启动设置：本次启动配置脚本。
    pub launch_options_script: Signal<String>,
    /// 临时启动脚本退出后恢复启动前配置快照。
    pub launch_options_restore_snapshot: Signal<bool>,
    /// 高级启动设置是否正在保存。
    pub launch_options_saving: Signal<bool>,
    /// Locate 页分页。
    pub locate_tab: Signal<LocateTab>,
    /// Locate 已有目录输入。
    pub locate_path: Signal<String>,
    /// Locate 下载目标目录。
    pub prepare_target: Signal<String>,
    /// 用户是否手动改过下载目标目录。
    pub prepare_target_touched: Signal<bool>,
    /// 更新检查渠道。
    pub channel: Signal<String>,
    /// 引导页昵称输入。
    pub profile_name: Signal<String>,
    /// 新建配置方案名称输入。
    pub config_profile_name: Signal<String>,
    /// 新建/导入配置方案所属客户端（ddnet / teeworlds）。
    pub config_profile_client: Signal<String>,
    /// 账号页当前选中的配置方案 ID。
    pub config_profile_selected: Signal<Option<String>>,
    /// 配置改名输入框内容。
    pub config_profile_rename: Signal<String>,
    /// 改名输入框当前同步的配置方案 ID。
    pub config_profile_rename_for: Signal<Option<String>>,
    /// Steam 目录覆盖检查结果缓存：(安装目录, 检查结果)。
    pub steam_overrides: Signal<Vec<(String, SteamOverrideInspection)>>,
    /// 是否正在打开文件选择对话框。
    pub picking_file: Signal<bool>,
    /// 窗口向中心收缩淡出动画进度（0 → 1，0 完整显示，1 裁剪到中心）。
    pub collapse_progress: Signal<f32>,
    /// 是否正在播放窗口收起/恢复动画。
    pub motion_busy: Signal<bool>,
    /// 窗口收起/恢复动画代次；新动画开启后旧定时器自动失效，支持随时打断。
    pub motion_gen: Stored<u64>,
    /// 窗口收起/恢复动画的目标进度（0 完整展开，1 收到中心）。
    pub motion_target: Stored<f32>,
    /// 是否正在播放退出动画，避免重复触发。
    pub exiting: Signal<bool>,
    /// F11 全屏切换是否处于中心收起阶段（尚未注入全屏切换）。
    pub fullscreen_collapse_pending: Stored<bool>,
    /// 是否已收到首个后端快照。
    pub snapshot_seen: Stored<bool>,
    /// 主窗口前置钩子是否已安装。
    pub window_hooks: Stored<bool>,
    /// 应用根所有者：定时器挂在其下，不随弹窗/页面子树销毁而取消。
    pub root_owner: Owner,
    /// 主窗口首次可见时是否已请求前置。
    pub window_shown_once: Stored<bool>,
}

impl UiCtx {
    /// 创建上下文，同时启动后台 worker。
    pub fn new(launcher_state: LauncherState) -> (Self, Rc<RefCell<Receiver<BackendEvent>>>) {
        let (tx, rx) = spawn_backend_worker();
        let initial_name = launcher_state.player_name.clone();
        let default_target = paths::default_ddnet_client_dir()
            .to_string_lossy()
            .replace('\\', "/");
        let ctx = Self {
            tx,
            phase: signal(UiPhase::Main),
            page: signal(Page::Home),
            snapshot: signal(AppSnapshot::default()),
            clock_tick: signal(0u64),
            launcher: signal(launcher_state),
            toast: signal(None),
            toast_at: stored(None),
            scan: signal(ScanUi::default()),
            prepare: signal(None),
            download: signal(None),
            download_starting: signal(false),
            update_result: signal(None),
            update_checking: signal(false),
            app_update: signal(None),
            app_update_checking: signal(false),
            app_update_apply_pending: signal(false),
            validate_result: signal(None),
            validating: signal(false),
            upsert_pending: signal(None),
            settings_saving: signal(false),
            pending_update_target: signal(None),
            client_update_seq: stored(0),
            updates_selected_client: signal(None),
            updates_expanded_clients: signal(Vec::new()),
            clients_collapsed_groups: signal(Vec::new()),
            clients_drag_hover: signal(false),
            background_lightweight: signal(false),
            official_releases: signal(None),
            official_loading: signal(None),
            official_installing: signal(None),
            official_progress: signal(None),
            official_expanded_notes: signal(Vec::new()),
            verify_progress: signal(None),
            disk_info: signal(None),
            settings_draft: signal(SettingsDraft::default()),
            settings_dirty: signal(false),
            settings_section: signal(SettingsSection::Appearance),
            settings_search: signal(String::new()),
            storage: signal(None),
            storage_busy: signal(None),
            storage_error: signal(None),
            storage_analysis_expanded: signal(Vec::new()),
            storage_analysis_notes_open: signal(false),
            confirm_restore_backup: signal(None),
            config_confirm: signal(None),
            confirm_delete_backup: signal(None),
            launching: signal(false),
            playtime_month: signal(String::new()),
            playtime_selected_day: signal(String::new()),
            fatal: signal(None),
            close_confirm: signal(false),
            show_add_dialog: signal(false),
            show_instance_picker: signal(false),
            instance_picker_query: signal(String::new()),
            confirm_remove: signal(None),
            launch_profile_target: signal(None),
            confirm_rollback: signal(None),
            add_dialog_path: signal(String::new()),
            add_dialog_name: signal(String::new()),
            add_dialog_default: signal(false),
            picking_directory: signal(false),
            rename_target: signal(None),
            rename_name: signal(String::new()),
            launch_options_target: signal(None),
            launch_options_arguments: signal(String::new()),
            launch_options_env: signal(String::new()),
            launch_options_working_dir: signal(String::new()),
            launch_options_script: signal(String::new()),
            launch_options_restore_snapshot: signal(false),
            launch_options_saving: signal(false),
            locate_tab: signal(LocateTab::Download),
            locate_path: signal(String::new()),
            prepare_target: signal(default_target),
            prepare_target_touched: signal(false),
            channel: signal("stable".to_string()),
            profile_name: signal(initial_name),
            config_profile_name: signal(String::new()),
            config_profile_client: signal("ddnet".to_string()),
            config_profile_selected: signal(None),
            config_profile_rename: signal(String::new()),
            config_profile_rename_for: signal(None),
            steam_overrides: signal(Vec::new()),
            picking_file: signal(false),
            collapse_progress: signal(0.0),
            motion_busy: signal(false),
            motion_gen: stored(0),
            motion_target: stored(0.0),
            exiting: signal(false),
            fullscreen_collapse_pending: stored(false),
            snapshot_seen: stored(false),
            window_hooks: stored(false),
            root_owner: Owner::current(),
            window_shown_once: stored(false),
        };
        (ctx, Rc::new(RefCell::new(rx)))
    }

    /// 发送请求。
    pub fn request(&self, request: BackendRequest) -> bool {
        if self.tx.send(request).is_err() {
            self.notify(
                ToastTone::Error,
                "后台服务已停止，请重启启动器。".to_string(),
            );
            return false;
        }
        true
    }

    /// 请求刷新快照。
    pub fn refresh(&self) {
        self.request(BackendRequest::RefreshSnapshot);
    }

    /// 切换主页面：页面常驻，仅切换可见性并触发页面进入逻辑。
    pub fn go_to_page(&self, page: Page) {
        let current = self.page.get_untracked();
        if current == page {
            return;
        }
        self.page.set(page);
        storage::on_page_enter(self, page);
    }

    /// 更新并立即持久化启动器状态。
    pub fn update_launcher(&self, update: impl FnOnce(&mut LauncherState)) {
        let mut state = self.launcher.get_untracked();
        update(&mut state);
        if let Err(error) = state.save(&paths::launcher_state_path()) {
            self.notify(ToastTone::Error, format!("保存启动器状态失败：{error}"));
            return;
        }
        self.launcher.set(state);
    }

    /// 把快照写入 UI 状态，必要时同步设置草稿与更新页所选客户端。
    pub fn apply_snapshot(&self, snapshot: AppSnapshot) {
        let previous_default_id = self.snapshot.get_untracked().default_client.map(|c| c.id);
        let next_default_id = snapshot.default_client.as_ref().map(|c| c.id.clone());
        if self.snapshot_seen.with(|seen| *seen) && previous_default_id != next_default_id {
            // 默认客户端切换后，旧客户端的更新检查结果/错误不再适用。
            self.update_result.set(None);
            self.update_checking.set(false);
            self.pending_update_target.set(None);
        }
        let current_selected = self.updates_selected_client.get_untracked();
        let still_valid = current_selected
            .as_ref()
            .is_some_and(|id| snapshot.clients.iter().any(|client| &client.id == id));
        let next_selected = if still_valid {
            current_selected
        } else {
            snapshot
                .default_client
                .as_ref()
                .map(|client| client.id.clone())
                .or_else(|| snapshot.clients.first().map(|client| client.id.clone()))
        };
        if let Some(client_id) = next_selected.as_ref().and_then(|id| {
            snapshot
                .clients
                .iter()
                .find(|client| &client.id == id)
                .map(|client| client.client_id.clone())
        }) {
            // 首次载入快照或选中项变化时保证所选分组可见。
            self.expand_updates_group(&client_id);
        }
        if self.updates_selected_client.get_untracked() != next_selected {
            self.updates_selected_client.set(next_selected);
            self.update_result.set(None);
            self.update_checking.set(false);
            self.pending_update_target.set(None);
            self.official_releases.set(None);
            self.official_loading.set(None);
            self.official_expanded_notes.set(Vec::new());
        }
        if !self.settings_dirty.get_untracked() {
            let launcher = self.launcher.get_untracked();
            self.settings_draft
                .set(SettingsDraft::from_parts(&snapshot.settings, &launcher));
        }
        let previous_today = self.snapshot.get_untracked().playtime.today;
        playtime::sync_selection(self, &previous_today, &snapshot.playtime.today);
        self.sync_config_profile_rename(&snapshot);
        self.snapshot.set(snapshot);
        self.maybe_auto_load_official_releases();
    }

    /// 发起安装并立即把活动任务切到 Installing，配合后端原子抢占防止双击并发。
    pub fn request_install_update(&self, job_id: &str) {
        if let Some(job) = self.download.get_untracked() {
            if job.id == job_id {
                match job.status {
                    crate::models::DownloadJobStatus::Installing => return,
                    crate::models::DownloadJobStatus::Verified => {
                        self.download.update(|slot| {
                            if let Some(job) = slot {
                                job.status = crate::models::DownloadJobStatus::Installing;
                            }
                        });
                    }
                    _ => return,
                }
            }
        }
        self.verify_progress.set(None);
        self.request(BackendRequest::InstallDownloadedUpdate {
            job_id: job_id.to_string(),
        });
    }

    /// 从恢复列表重新发起安装，并把该任务提升为当前活动卡片。
    pub fn request_install_recovery(&self, job: &DownloadJob) {
        if self.download.get_untracked().is_some_and(|active| {
            matches!(
                active.status,
                crate::models::DownloadJobStatus::Pending
                    | crate::models::DownloadJobStatus::Downloading
                    | crate::models::DownloadJobStatus::Installing
            )
        }) {
            self.notify(
                ToastTone::Info,
                "已有下载或安装任务进行中，请稍后再试。".to_string(),
            );
            return;
        }
        let mut installing = job.clone();
        installing.status = crate::models::DownloadJobStatus::Installing;
        self.download.set(Some(installing));
        self.verify_progress.set(None);
        self.request(BackendRequest::InstallDownloadedUpdate {
            job_id: job.id.clone(),
        });
    }

    /// 判断后台下载事件是否属于当前活动的单任务槽位。
    pub(crate) fn accept_job_event(&self, job_id: &str) -> bool {
        self.download
            .get_untracked()
            .is_none_or(|job| job.id == job_id)
    }

    /// 将扫描进度事件折叠到视图模型。
    pub(crate) fn apply_scan_progress(&self, progress: ScanProgress) {
        // 忽略扫描结束后才到达的迟到进度事件，避免把 running 重新置为 true。
        if !self.scan.get_untracked().running {
            return;
        }
        match progress {
            ScanProgress::Phase(phase_event) => {
                let crate::service::events::ScanPhaseEvent::PhaseStarted { phase } = phase_event;
                self.scan.update(|scan| {
                    scan.running = true;
                    scan.phase = Some(phase);
                    scan.note = match phase {
                        crate::service::events::ScanPhase::Started => {
                            "正在准备扫描位置…".to_string()
                        }
                        crate::service::events::ScanPhase::Scanning => {
                            "正在扫描常见安装位置…".to_string()
                        }
                    };
                });
            }
            ScanProgress::DirectoryStarted { root } => {
                let root_text = root.to_string_lossy().to_string();
                self.scan.update(|scan| {
                    scan.running = true;
                    scan.root = root_text.clone();
                    scan.note = format!("正在扫描 {root_text}");
                });
            }
            ScanProgress::FoundChanged { found } => {
                self.scan.update(|scan| {
                    scan.running = true;
                    scan.found = found;
                });
            }
            ScanProgress::DirectoryCompleted {
                root,
                scanned,
                found,
            } => {
                let root_text = root.to_string_lossy().to_string();
                self.scan.update(|scan| {
                    scan.running = true;
                    scan.root = root_text.clone();
                    scan.scanned = scan.scanned.saturating_add(scanned);
                    scan.found = found;
                    scan.note = format!("{root_text} 完成，累计发现 {found} 个候选");
                });
            }
            ScanProgress::DirectorySkipped { root, reason } => {
                let root_text = root.to_string_lossy().to_string();
                self.scan.update(|scan| {
                    scan.running = true;
                    scan.note = format!("跳过 {root_text}：{reason}");
                });
            }
        }
    }

    /// 发送扫描请求。
    pub fn start_scan(&self) {
        if self.scan.get_untracked().running {
            return;
        }
        self.scan.set(ScanUi {
            running: true,
            phase: None,
            root: String::new(),
            found: 0,
            scanned: 0,
            note: "正在启动扫描…".to_string(),
        });
        self.request(BackendRequest::ScanClients);
    }

    /// 发送取消扫描请求。
    pub fn cancel_scan(&self) {
        self.scan.update(|scan| {
            scan.note = "正在取消扫描，等待文件句柄释放…".to_string();
        });
        self.request(BackendRequest::CancelScan);
    }

    /// 打开添加客户端弹窗。
    pub fn open_add_dialog(&self) {
        if self.picking_directory.get_untracked() {
            return;
        }
        self.add_dialog_path.set(String::new());
        self.add_dialog_name.set(String::new());
        self.add_dialog_default.set(false);
        self.validate_result.set(None);
        self.validating.set(false);
        self.upsert_pending.set(None);
        self.show_add_dialog.set(true);
    }

    /// 打开主页实例选择弹窗。
    pub fn open_instance_picker(&self) {
        self.instance_picker_query.set(String::new());
        self.show_instance_picker.set(true);
    }

    /// 关闭主页实例选择弹窗并清空搜索词。
    pub fn close_instance_picker(&self) {
        self.show_instance_picker.set(false);
        self.instance_picker_query.set(String::new());
    }

    /// 打开系统文件夹选择对话框，选中后填入路径并自动校验。
    pub fn pick_add_dialog_directory(&self) {
        if self.picking_directory.get_untracked()
            || self.validating.get_untracked()
            || self.upsert_pending.get_untracked().is_some()
        {
            return;
        }
        let Some(path) = self.pick_existing_directory(
            &self.add_dialog_path.get_untracked().clone(),
            "选择客户端目录",
        ) else {
            return;
        };
        self.add_dialog_path.set(path);
        self.validate_add_dialog();
    }

    /// 打开系统文件夹选择对话框，选中后填入安装目录并重新探测磁盘。
    pub fn pick_prepare_directory(&self) {
        if self.picking_directory.get_untracked()
            || self
                .prepare
                .get_untracked()
                .is_some_and(|prepare| !prepare.done)
        {
            return;
        }
        let Some(path) = self.pick_existing_directory(
            &self.prepare_target.get_untracked().clone(),
            "选择 DDNet 安装目录",
        ) else {
            return;
        };
        self.prepare_target.set(path.clone());
        self.prepare_target_touched.set(true);
        self.request(BackendRequest::ProbeDisk { path });
    }

    /// 打开系统文件夹选择对话框，选中后填入已有客户端目录并自动校验。
    pub fn pick_locate_directory(&self) {
        if self.picking_directory.get_untracked()
            || self.validating.get_untracked()
            || self.upsert_pending.get_untracked().is_some()
        {
            return;
        }
        let Some(path) = self.pick_existing_directory(
            &self.locate_path.get_untracked().clone(),
            "选择已有客户端目录",
        ) else {
            return;
        };
        self.locate_path.set(path);
        self.validate_locate_dir();
    }

    /// 打开系统文件选择对话框选择配置方案 zip；取消或失败时返回 `None`。
    pub(crate) fn pick_config_import_file(&self) -> Option<String> {
        if self.picking_file.get_untracked() {
            return None;
        }
        self.picking_file.set(true);
        let result = crate::service::pick_file_with_title(None, "选择配置方案配置包（.zip）");
        self.picking_file.set(false);
        match result {
            Ok(path) => path,
            Err(error) => {
                self.notify(ToastTone::Error, format!("选择文件失败：{error}"));
                None
            }
        }
    }

    /// 打开系统文件夹选择对话框；取消或失败时返回 `None`。
    pub(crate) fn pick_existing_directory(&self, initial: &str, title: &str) -> Option<String> {
        self.picking_directory.set(true);
        let initial = initial.trim();
        let initial = (!initial.is_empty()).then_some(initial);
        let result = crate::service::pick_directory_with_title(initial, title);
        self.picking_directory.set(false);
        match result {
            Ok(path) => path,
            Err(error) => {
                self.notify(ToastTone::Error, format!("选择文件夹失败：{error}"));
                None
            }
        }
    }

    /// 校验添加弹窗里的目录。
    pub fn validate_add_dialog(&self) {
        if self.upsert_pending.get_untracked().is_some() || self.picking_directory.get_untracked() {
            return;
        }
        let path = self.add_dialog_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写客户端目录。".to_string());
            return;
        }
        self.validate_result.set(None);
        self.validating.set(true);
        self.request(BackendRequest::ValidateDir { path });
    }

    /// 保存添加弹窗里的客户端，等待后端校验结果后再关闭弹窗。
    pub fn save_add_dialog(&self) {
        if self.upsert_pending.get_untracked().is_some() || self.picking_directory.get_untracked() {
            return;
        }
        let path = self.add_dialog_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写客户端目录。".to_string());
            return;
        }
        let is_default = self.add_dialog_default.get_untracked();
        let custom_name = self.add_dialog_name.get_untracked().trim().to_string();
        self.upsert_pending.set(Some(UpsertClientTarget::AddDialog));
        self.validating.set(false);
        self.request(BackendRequest::UpsertClient {
            path,
            is_default,
            custom_name: (!custom_name.is_empty()).then_some(custom_name),
            target: UpsertClientTarget::AddDialog,
        });
    }

    /// 打开客户端重命名弹窗。
    pub fn open_rename_dialog(&self, client: &ClientInstallation) {
        self.rename_name.set(client.display_name.clone());
        self.rename_target.set(Some(client.clone()));
    }

    /// 提交客户端重命名请求。
    pub fn save_rename_dialog(&self) {
        let Some(client) = self.rename_target.get_untracked() else {
            return;
        };
        let name = self.rename_name.get_untracked().trim().to_string();
        if name.is_empty() {
            self.notify(ToastTone::Error, "客户端名称不能为空。".to_string());
            return;
        }
        self.request(BackendRequest::RenameClient {
            id: client.id,
            name,
        });
        self.rename_target.set(None);
    }

    /// Locate 页校验已有目录。
    pub fn validate_locate_dir(&self) {
        if self.upsert_pending.get_untracked().is_some() {
            return;
        }
        let path = self.locate_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写已有客户端目录。".to_string());
            return;
        }
        self.validate_result.set(None);
        self.validating.set(true);
        self.request(BackendRequest::ValidateDir { path });
    }

    /// Locate 页保存已有目录，等待后端结果后再前进。
    pub fn save_locate_dir(&self) {
        if self.upsert_pending.get_untracked().is_some() {
            return;
        }
        let path = self.locate_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写已有客户端目录。".to_string());
            return;
        }
        self.upsert_pending.set(Some(UpsertClientTarget::Locate));
        self.validating.set(false);
        self.request(BackendRequest::UpsertClient {
            path,
            is_default: true,
            custom_name: None,
            target: UpsertClientTarget::Locate,
        });
    }

    /// 发起首次下载准备。
    pub fn start_prepare(&self) {
        let target = self.prepare_target.get_untracked().trim().to_string();
        if target.is_empty() {
            self.notify(ToastTone::Error, "请先填写 DDNet 安装目录。".to_string());
            return;
        }
        self.prepare.set(Some(PrepareUi {
            stage: PrepareStage::QueryRelease,
            progress: 0.0,
            detail: "正在查询 DDNet 最新版本…".to_string(),
            done: false,
            canceled: false,
            error: None,
            client_ready: false,
            client: None,
        }));
        self.request(BackendRequest::StartPrepare { target_dir: target });
    }

    /// 取消首次下载准备。
    pub fn cancel_prepare(&self) {
        self.request(BackendRequest::CancelPrepare);
    }

    /// 进入导览页并同步导览背景页面。
    pub fn enter_tour_page(&self) {
        let stop = self.launcher.get_untracked().tour_stop;
        self.go_to_page(match stop {
            crate::onboarding::TourStop::Home => Page::Home,
            crate::onboarding::TourStop::Clients => Page::Clients,
            crate::onboarding::TourStop::Updates => Page::Updates,
            crate::onboarding::TourStop::Settings => Page::Settings,
        });
    }

    /// 当前是否有任意全局弹窗处于打开状态。
    pub(crate) fn modal_open(&self) -> bool {
        self.show_instance_picker.get()
            || self.show_add_dialog.get()
            || self.rename_target.get().is_some()
            || self.launch_profile_target.get().is_some()
            || self.launch_options_target.get().is_some()
            || self.config_confirm.get().is_some()
            || self.confirm_remove.get().is_some()
            || self.confirm_rollback.get().is_some()
            || self.confirm_restore_backup.get().is_some()
            || self.confirm_delete_backup.get().is_some()
            || self.close_confirm.get()
    }

    /// 点击标题栏关闭按钮时按设置处理。
    pub fn request_close(&self) {
        if self.phase.get_untracked() != UiPhase::Main {
            self.quit_with_animation();
            return;
        }
        let behavior = self
            .snapshot
            .get_untracked()
            .settings
            .close_behavior
            .to_ascii_lowercase();
        match behavior.as_str() {
            "minimize" | "minimize_to_tray" | "tray" => {
                self.hide_to_tray_with_animation();
            }
            "ask" => {
                self.close_confirm.set(true);
            }
            _ => self.quit_with_animation(),
        }
    }
}
