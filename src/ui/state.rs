//! UI 运行时状态、上下文与表单草稿。

use super::backend_bridge::{
    spawn_backend_worker, AppSnapshot, BackendEvent, BackendRequest, UpsertClientTarget,
};
use crate::models::{
    AppSettings, ClientInstallation, ClientUpdateCheck, DownloadJob, InstallHistoryRecord,
    NetworkRouteConfig, NetworkRouteMode,
};
use crate::onboarding::LauncherState;
use crate::panel_appearance::PanelAppearanceSettings;
use crate::paths;
use crate::service::events::{PrepareProgress, PrepareStage, ScanProgress};
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

mod motion;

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
        ctx.restore_window_with_animation();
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

/// 设置页可编辑草稿。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsDraft {
    /// 网络路由模式。
    pub route_mode: NetworkRouteMode,
    /// 本地代理地址。
    pub proxy_url: String,
    /// 扫描排除路径（每行一个）。
    pub scan_excluded_paths: String,
    /// 扫描最大结果数（留空为默认）。
    pub scan_max_results: String,
    /// 扫描超时秒数（留空为默认）。
    pub scan_timeout_secs: String,
    /// 启动客户端后最小化面板。
    pub close_panel_after_launch: bool,
    /// 退出游戏后弹出启动器。
    pub exit_game_show_launcher: bool,
    /// 关闭主窗口行为：ask / exit / minimize_to_tray。
    pub close_behavior: String,
    /// 开机自启。
    pub autostart: bool,
    /// 启动后自动检查更新。
    pub auto_check_updates: bool,
    /// 额外信任 host（每行一个）。
    pub extra_trusted_hosts: String,
    /// 镜像前缀（每行一个）。
    pub mirror_prefixes: String,
    /// 是否使用自维护 manifest。
    pub use_manifest_source: bool,
    /// 自维护 manifest 地址。
    pub manifest_url: String,
    /// 启动器昵称。
    pub player_name: String,
    /// 面板背景外观设置（毛玻璃与不透明度）。
    pub panel_appearance: PanelAppearanceSettings,
}

impl Default for SettingsDraft {
    fn default() -> Self {
        Self::from_parts(&AppSettings::default(), &LauncherState::default())
    }
}

impl SettingsDraft {
    /// 从设置与启动器状态构造草稿。
    pub fn from_parts(settings: &AppSettings, launcher: &LauncherState) -> Self {
        let (route_mode, proxy_url) = match &settings.network_route {
            Some(route) => (
                route.mode.clone(),
                route.local_proxy_url.clone().unwrap_or_default(),
            ),
            None => (NetworkRouteMode::Direct, String::new()),
        };
        Self {
            route_mode,
            proxy_url,
            scan_excluded_paths: settings.scan_excluded_paths.join("\n"),
            scan_max_results: settings
                .scan_max_results
                .map(|value| value.to_string())
                .unwrap_or_default(),
            scan_timeout_secs: settings
                .scan_timeout_secs
                .map(|value| value.to_string())
                .unwrap_or_default(),
            close_panel_after_launch: settings.close_panel_after_launch,
            exit_game_show_launcher: settings.exit_game_show_launcher,
            close_behavior: settings.close_behavior.clone(),
            autostart: settings.autostart,
            auto_check_updates: settings.auto_check_updates,
            extra_trusted_hosts: settings.extra_trusted_hosts.join("\n"),
            mirror_prefixes: settings.mirror_prefixes.join("\n"),
            use_manifest_source: launcher.use_manifest_source,
            manifest_url: launcher.manifest_url.clone(),
            player_name: launcher.player_name.clone(),
            panel_appearance: settings.panel_appearance,
        }
    }

    /// 合并回应用设置；保留未在草稿中出现的字段。
    pub fn apply_to_settings(&self, base: &AppSettings) -> Result<AppSettings, String> {
        let route = match self.route_mode {
            NetworkRouteMode::Direct => Some(NetworkRouteConfig::direct()),
            NetworkRouteMode::AutoDetect => Some(NetworkRouteConfig {
                mode: NetworkRouteMode::AutoDetect,
                local_proxy_url: None,
            }),
            NetworkRouteMode::LocalProxy => {
                let proxy = self.proxy_url.trim();
                if proxy.is_empty() {
                    return Err(
                        "本地代理模式需要填写代理地址，例如 http://127.0.0.1:7890".to_string()
                    );
                }
                if !(proxy.starts_with("http://") || proxy.starts_with("https://")) {
                    return Err(
                        "代理地址仅支持 http:// 或 https://（当前未启用 socks 支持）".to_string(),
                    );
                }
                let parsed = reqwest::Url::parse(proxy)
                    .map_err(|error| format!("代理地址格式无效：{error}"))?;
                if parsed.host_str().is_none() {
                    return Err("代理地址缺少主机名。".to_string());
                }
                Some(NetworkRouteConfig {
                    mode: NetworkRouteMode::LocalProxy,
                    local_proxy_url: Some(proxy.to_string()),
                })
            }
        };
        let scan_max_results = parse_optional_usize(&self.scan_max_results, "扫描最大结果数", 1)?;
        let scan_timeout_secs = parse_optional_u64(&self.scan_timeout_secs, "扫描超时秒数", 3)?;
        let mut settings = base.clone();
        settings.network_route = route;
        settings.scan_excluded_paths = split_lines(&self.scan_excluded_paths);
        settings.scan_max_results = scan_max_results;
        settings.scan_timeout_secs = scan_timeout_secs;
        settings.close_panel_after_launch = self.close_panel_after_launch;
        settings.exit_game_show_launcher = self.exit_game_show_launcher;
        settings.close_behavior = self.close_behavior.clone();
        settings.autostart = self.autostart;
        settings.auto_check_updates = self.auto_check_updates;
        settings.extra_trusted_hosts = split_hosts(&self.extra_trusted_hosts);
        settings.mirror_prefixes = split_hosts(&self.mirror_prefixes);
        settings.panel_appearance = PanelAppearanceSettings {
            blur: self.panel_appearance.blur,
            blur_opacity: self.panel_appearance.blur_opacity.min(100),
            opacity: self.panel_appearance.opacity.min(100),
        };
        Ok(settings)
    }
}

/// 把多行文本拆成非空项（保留路径中的逗号）。
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// 把多行/逗号分隔文本拆成 host 或前缀列表。
pub(crate) fn split_hosts(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_optional_usize(text: &str, label: &str, minimum: usize) -> Result<Option<usize>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value = trimmed
        .parse::<usize>()
        .map_err(|_| format!("{label}需要是正整数"))?;
    if value < minimum {
        return Err(format!("{label}不能小于 {minimum}"));
    }
    Ok(Some(value))
}

fn parse_optional_u64(text: &str, label: &str, minimum: u64) -> Result<Option<u64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value = trimmed
        .parse::<u64>()
        .map_err(|_| format!("{label}需要是正整数"))?;
    if value < minimum {
        return Err(format!("{label}不能小于 {minimum}"));
    }
    Ok(Some(value))
}

pub(crate) use motion::BootParticle;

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
    /// 最近一次下载校验进度：(客户端安装 ID, 已读字节, 总字节)。
    pub verify_progress: Signal<Option<(String, u64, u64)>>,
    /// 最近一次磁盘探测结果。
    pub disk_info: Signal<Option<DiskUi>>,
    /// 设置草稿。
    pub settings_draft: Signal<SettingsDraft>,
    /// 设置草稿是否有未保存修改。
    pub settings_dirty: Signal<bool>,
    /// 是否正在执行启动动作。
    pub launching: Signal<bool>,
    /// 后端致命错误信息。
    pub fatal: Signal<Option<String>>,
    /// 关闭确认弹窗。
    pub close_confirm: Signal<bool>,
    /// 是否显示添加客户端弹窗。
    pub show_add_dialog: Signal<bool>,
    /// 待移除的客户端。
    pub confirm_remove: Signal<Option<ClientInstallation>>,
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
    /// 页面/引导步骤入场位移（逻辑点，正值起始，弹簧归零）。
    pub page_slide: AnimatedValue,
    /// 弹窗进入动画（0 → 1）。
    pub modal_enter: AnimatedValue,
    /// Toast 进入动画（0 → 1）。
    pub toast_enter: AnimatedValue,
    /// 启动入场：左侧导航轴淡入进度（0 → 1，淡入完成后右侧主面板再展开）。
    pub boot_side_alpha: AnimatedValue,
    /// 右侧主面板入场横向位移（逻辑点，负值起始，弹簧归零，跟随左侧从左向右滑入）。
    pub boot_main: AnimatedValue,
    /// 启动卷轴：右侧主面板从左向右展开的裁剪形状。
    pub boot_main_clip: Signal<nsh_core::ClipInset>,
    /// 卷轴入场光点粒子集。
    pub boot_particles: Vec<BootParticle>,
    /// 退出出场动画进度（0 → 1）。
    pub exit_progress: AnimatedValue,
    /// 窗口最小化/恢复只做纯平移，命中 nsh 运动缓存保持高刷新率。
    /// 最小化/恢复动画：横向位移（逻辑点）。
    pub motion_dx: AnimatedValue,
    /// 最小化/恢复动画：纵向位移（逻辑点）。
    pub motion_dy: AnimatedValue,
    /// 是否正在播放最小化/恢复动画。
    pub motion_busy: Signal<bool>,
    /// 窗口收起/展开动画代次；新动画开启后旧定时器自动失效，支持随时打断。
    pub motion_gen: Stored<u64>,
    /// 是否正在播放退出/隐藏动画，避免重复触发。
    pub exiting: Signal<bool>,
    /// 是否已收到首个后端快照。
    pub snapshot_seen: Stored<bool>,
    /// 主窗口生命周期动效钩子是否已安装。
    pub window_hooks: Stored<bool>,
    /// 应用根所有者：定时器挂在其下，不随弹窗/页面子树销毁而取消。
    pub root_owner: Owner,
    /// 启动卷轴是否已播放或已落定（等到主窗口首次可见且获得焦点再播放，避免后台启动时耗掉动画）。
    pub boot_started: Stored<bool>,
    /// 启动等待代次：可见但未获焦点时延迟落定，窗口状态变化会取消旧回退。
    pub boot_wait_gen: Stored<u32>,
}

impl UiCtx {
    /// 创建上下文，同时启动后台 worker。
    pub fn new(launcher_state: LauncherState) -> (Self, Rc<RefCell<Receiver<BackendEvent>>>) {
        let (tx, rx) = spawn_backend_worker();
        let initial_name = launcher_state.player_name.clone();
        let default_target = paths::default_ddnet_client_dir()
            .to_string_lossy()
            .replace('\\', "/");
        let (boot_side_alpha, boot_main, boot_main_clip, boot_particles) = motion::initial_boot();
        let ctx = Self {
            tx,
            phase: signal(UiPhase::Main),
            page: signal(Page::Home),
            snapshot: signal(AppSnapshot::default()),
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
            validate_result: signal(None),
            validating: signal(false),
            upsert_pending: signal(None),
            settings_saving: signal(false),
            pending_update_target: signal(None),
            client_update_seq: stored(0),
            verify_progress: signal(None),
            disk_info: signal(None),
            settings_draft: signal(SettingsDraft::default()),
            settings_dirty: signal(false),
            launching: signal(false),
            fatal: signal(None),
            close_confirm: signal(false),
            show_add_dialog: signal(false),
            confirm_remove: signal(None),
            confirm_rollback: signal(None),
            add_dialog_path: signal(String::new()),
            add_dialog_name: signal(String::new()),
            add_dialog_default: signal(false),
            picking_directory: signal(false),
            rename_target: signal(None),
            rename_name: signal(String::new()),
            locate_tab: signal(LocateTab::Download),
            locate_path: signal(String::new()),
            prepare_target: signal(default_target),
            prepare_target_touched: signal(false),
            channel: signal("stable".to_string()),
            profile_name: signal(initial_name),
            page_slide: animated_value(0.0),
            modal_enter: animated_value(1.0),
            toast_enter: animated_value(1.0),
            boot_side_alpha,
            boot_main,
            boot_main_clip: signal(boot_main_clip),
            boot_particles,
            exit_progress: animated_value(0.0),
            motion_dx: animated_value(0.0),
            motion_dy: animated_value(0.0),
            motion_busy: signal(false),
            motion_gen: stored(0),
            exiting: signal(false),
            snapshot_seen: stored(false),
            window_hooks: stored(false),
            root_owner: Owner::current(),
            boot_started: stored(false),
            boot_wait_gen: stored(0),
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

    /// 切换主页面并播放入场动画。
    pub fn go_to_page(&self, page: Page) {
        if self.page.get_untracked() == page {
            return;
        }
        self.page.set(page);
        self.play_page_enter();
    }

    /// 更新并立即持久化启动器状态。
    pub fn update_launcher(&self, update: impl FnOnce(&mut LauncherState)) {
        let before = self.launcher.get_untracked().onboarding_step;
        self.launcher.update(update);
        let mut state = self.launcher.get_untracked();
        if let Err(error) = state.save(&paths::launcher_state_path()) {
            self.notify(ToastTone::Error, format!("保存启动器状态失败：{error}"));
            return;
        }
        let step_changed = state.onboarding_step != before;
        self.launcher.set(state);
        if step_changed {
            self.play_page_enter();
        }
    }

    /// 把快照写入 UI 状态，必要时同步设置草稿。
    pub fn apply_snapshot(&self, snapshot: AppSnapshot) {
        let previous_default_id = self.snapshot.get_untracked().default_client.map(|c| c.id);
        let next_default_id = snapshot.default_client.as_ref().map(|c| c.id.clone());
        if self.snapshot_seen.with(|seen| *seen) && previous_default_id != next_default_id {
            // 默认客户端切换后，旧客户端的更新检查结果/错误不再适用。
            self.update_result.set(None);
            self.update_checking.set(false);
            self.pending_update_target.set(None);
        }
        if !self.settings_dirty.get_untracked() {
            let launcher = self.launcher.get_untracked();
            self.settings_draft
                .set(SettingsDraft::from_parts(&snapshot.settings, &launcher));
        }
        self.snapshot.set(snapshot);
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
        self.play_modal_enter();
    }

    /// 打开系统文件夹选择对话框，选中后填入路径并自动校验。
    pub fn pick_add_dialog_directory(&self) {
        if self.picking_directory.get_untracked()
            || self.validating.get_untracked()
            || self.upsert_pending.get_untracked().is_some()
        {
            return;
        }
        let initial = self.add_dialog_path.get_untracked().trim().to_string();
        self.picking_directory.set(true);
        let initial = (!initial.is_empty()).then_some(initial.as_str());
        match crate::service::pick_directory(initial) {
            Ok(Some(path)) => {
                self.picking_directory.set(false);
                self.add_dialog_path.set(path);
                self.validate_add_dialog();
            }
            Ok(None) => {
                self.picking_directory.set(false);
            }
            Err(error) => {
                self.picking_directory.set(false);
                self.notify(ToastTone::Error, format!("选择文件夹失败：{error}"));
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
            self.notify(ToastTone::Error, "请先填写 DDNet 客户端目录。".to_string());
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
            self.notify(ToastTone::Error, "请先填写 DDNet 客户端目录。".to_string());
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
        self.play_modal_enter();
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
            self.notify(ToastTone::Error, "请先填写已有 DDNet 目录。".to_string());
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
            self.notify(ToastTone::Error, "请先填写已有 DDNet 目录。".to_string());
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
                self.play_modal_enter();
            }
            _ => self.quit_with_animation(),
        }
    }
}
