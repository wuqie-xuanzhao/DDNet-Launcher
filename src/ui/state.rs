//! UI 运行时状态、上下文与表单草稿。

use super::backend_bridge::{spawn_backend_worker, AppSnapshot, BackendEvent, BackendRequest};
use crate::models::{
    AppSettings, ClientInstallation, ClientUpdateCheck, DownloadJob, InstallHistoryRecord,
    NetworkRouteConfig, NetworkRouteMode, ScanClientInstallationsOptions,
};
use crate::onboarding::LauncherState;
use crate::paths;
use crate::service::events::{AppEvent, PrepareProgress, PrepareStage, ScanProgress};
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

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
    /// 允许静默更新。
    pub allow_silent_update: bool,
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
            allow_silent_update: settings.allow_silent_update,
            autostart: settings.autostart,
            auto_check_updates: settings.auto_check_updates,
            extra_trusted_hosts: settings.extra_trusted_hosts.join("\n"),
            mirror_prefixes: settings.mirror_prefixes.join("\n"),
            use_manifest_source: launcher.use_manifest_source,
            manifest_url: launcher.manifest_url.clone(),
            player_name: launcher.player_name.clone(),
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
                if !(proxy.starts_with("http://")
                    || proxy.starts_with("https://")
                    || proxy.starts_with("socks5://"))
                {
                    return Err("代理地址需要以 http://、https:// 或 socks5:// 开头".to_string());
                }
                Some(NetworkRouteConfig {
                    mode: NetworkRouteMode::LocalProxy,
                    local_proxy_url: Some(proxy.to_string()),
                })
            }
        };
        let scan_max_results = parse_optional_usize(&self.scan_max_results, "扫描最大结果数")?;
        let scan_timeout_secs = parse_optional_u64(&self.scan_timeout_secs, "扫描超时秒数")?;
        let mut settings = base.clone();
        settings.network_route = route;
        settings.scan_excluded_paths = split_lines(&self.scan_excluded_paths);
        settings.scan_max_results = scan_max_results;
        settings.scan_timeout_secs = scan_timeout_secs;
        settings.close_panel_after_launch = self.close_panel_after_launch;
        settings.exit_game_show_launcher = self.exit_game_show_launcher;
        settings.close_behavior = self.close_behavior.clone();
        settings.allow_silent_update = self.allow_silent_update;
        settings.autostart = self.autostart;
        settings.auto_check_updates = self.auto_check_updates;
        settings.extra_trusted_hosts = split_hosts(&self.extra_trusted_hosts);
        settings.mirror_prefixes = split_hosts(&self.mirror_prefixes);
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

fn parse_optional_usize(text: &str, label: &str) -> Result<Option<usize>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<usize>()
        .map(Some)
        .map_err(|_| format!("{label}需要是非负整数"))
}

fn parse_optional_u64(text: &str, label: &str) -> Result<Option<u64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("{label}需要是非负整数"))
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
    /// 是否显示添加客户端目录弹窗。
    pub show_add_dialog: Signal<bool>,
    /// 待移除的客户端。
    pub confirm_remove: Signal<Option<ClientInstallation>>,
    /// 待回滚的安装历史。
    pub confirm_rollback: Signal<Option<InstallHistoryRecord>>,
    /// 添加目录弹窗路径输入。
    pub add_dialog_path: Signal<String>,
    /// 添加目录弹窗是否设为默认。
    pub add_dialog_default: Signal<bool>,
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
    /// 页面/引导步骤进入动画（0 → 1）。
    pub page_enter: AnimatedValue,
    /// 弹窗进入动画（0 → 1）。
    pub modal_enter: AnimatedValue,
    /// Toast 进入动画（0 → 1）。
    pub toast_enter: AnimatedValue,
    /// 是否已收到首个后端快照。
    pub snapshot_seen: Stored<bool>,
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
            launcher: signal(launcher_state),
            toast: signal(None),
            toast_at: stored(None),
            scan: signal(ScanUi::default()),
            prepare: signal(None),
            download: signal(None),
            update_result: signal(None),
            update_checking: signal(false),
            app_update: signal(None),
            app_update_checking: signal(false),
            validate_result: signal(None),
            validating: signal(false),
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
            add_dialog_default: signal(false),
            locate_tab: signal(LocateTab::Download),
            locate_path: signal(String::new()),
            prepare_target: signal(default_target),
            prepare_target_touched: signal(false),
            channel: signal("stable".to_string()),
            profile_name: signal(initial_name),
            page_enter: animated_value(1.0),
            modal_enter: animated_value(1.0),
            toast_enter: animated_value(1.0),
            snapshot_seen: stored(false),
        };
        (ctx, Rc::new(RefCell::new(rx)))
    }

    /// 发送请求。
    pub fn request(&self, request: BackendRequest) {
        if self.tx.send(request).is_err() {
            self.notify(
                ToastTone::Error,
                "后台服务已停止，请重启启动器。".to_string(),
            );
        }
    }

    /// 请求刷新快照。
    pub fn refresh(&self) {
        self.request(BackendRequest::RefreshSnapshot);
    }

    /// 显示提示条。
    pub fn notify(&self, tone: ToastTone, message: impl Into<String>) {
        self.toast.set(Some(Toast {
            message: message.into(),
            tone,
        }));
        self.toast_at.with(|slot| *slot = Some(Instant::now()));
        self.toast_enter.set(0.0);
        let _ = self
            .toast_enter
            .timing(1.0, super::theme::MOTION_OVERLAY, Easing::EaseOut);
    }

    /// 切换主页面并播放入场动画。
    pub fn go_to_page(&self, page: Page) {
        if self.page.get_untracked() == page {
            return;
        }
        self.page.set(page);
        self.play_page_enter();
    }

    /// 播放页面/引导步骤入场动画。
    pub fn play_page_enter(&self) {
        self.page_enter.set(0.0);
        let _ = self
            .page_enter
            .timing(1.0, super::theme::MOTION_PAGE, Easing::EaseOut);
    }

    /// 播放弹窗入场动画。
    pub fn play_modal_enter(&self) {
        self.modal_enter.set(0.0);
        let _ = self
            .modal_enter
            .timing(1.0, super::theme::MOTION_OVERLAY, Easing::EaseOut);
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
        if !self.settings_dirty.get_untracked() {
            let launcher = self.launcher.get_untracked();
            self.settings_draft
                .set(SettingsDraft::from_parts(&snapshot.settings, &launcher));
        }
        self.snapshot.set(snapshot);
    }

    /// 处理一条后台事件。
    pub fn handle_event(&self, event: BackendEvent) {
        match event {
            BackendEvent::App(event) => self.handle_app_event(event),
            BackendEvent::Snapshot(snapshot) => self.apply_snapshot(*snapshot),
            BackendEvent::ScanFinished { result } => {
                self.scan.update(|scan| {
                    scan.running = false;
                    scan.note = match &result {
                        Ok(count) => format!("扫描完成，发现 {count} 个完整客户端。"),
                        Err(error) => format!("扫描失败：{error}"),
                    };
                });
                match result {
                    Ok(count) => self.notify(
                        ToastTone::Success,
                        format!("扫描完成，发现 {count} 个完整客户端。"),
                    ),
                    Err(error) => self.notify(ToastTone::Error, format!("扫描失败：{error}")),
                }
            }
            BackendEvent::ValidateFinished { result } => {
                self.validating.set(false);
                self.validate_result.set(Some(result.clone()));
                if let Err(error) = result {
                    self.notify(ToastTone::Error, format!("目录校验未通过：{error}"));
                }
            }
            BackendEvent::ClientUpdateFinished { result } => {
                self.update_checking.set(false);
                match &result {
                    Ok(check) => {
                        if check.needs_update {
                            self.notify(
                                ToastTone::Info,
                                format!(
                                    "发现新版本 {}（当前 {}）。",
                                    check.latest_version,
                                    check.current_version.as_deref().unwrap_or("未知")
                                ),
                            );
                        } else {
                            self.notify(ToastTone::Success, "当前已是最新版本。".to_string());
                        }
                    }
                    Err(error) => self.notify(ToastTone::Error, format!("检查更新失败：{error}")),
                }
                self.update_result.set(Some(result));
            }
            BackendEvent::AppUpdateFinished { result } => {
                self.app_update_checking.set(false);
                let mapped = result.map(|check| AppUpdateUi {
                    current_version: check.current_version,
                    latest_version: check.latest_version,
                    has_update: check.has_update,
                    release_url: check.release_url,
                    release_notes: check.release_notes,
                });
                match &mapped {
                    Ok(check) if check.has_update => self.notify(
                        ToastTone::Info,
                        format!("启动器有新版本 {}。", check.latest_version),
                    ),
                    Ok(_) => self.notify(ToastTone::Success, "启动器已是最新版本。".to_string()),
                    Err(error) => {
                        self.notify(ToastTone::Error, format!("检查启动器更新失败：{error}"))
                    }
                }
                self.app_update.set(Some(mapped));
            }
            BackendEvent::DiskProbeFinished { result } => {
                if let Ok(probe) = result {
                    self.disk_info.set(Some(DiskUi {
                        free_bytes: probe.free_bytes,
                        total_bytes: probe.total_bytes,
                        is_ssd: probe.is_ssd,
                        mount_point: probe.mount_point,
                    }));
                }
            }
            BackendEvent::LaunchFinished { result } => {
                self.launching.set(false);
                match result {
                    Ok(name) => {
                        self.notify(ToastTone::Success, format!("已启动 {name}。"));
                        let settings = self.snapshot.get_untracked().settings;
                        if settings.close_panel_after_launch {
                            super::window_ops::minimize_main_window();
                        }
                    }
                    Err(error) => self.notify(ToastTone::Error, format!("启动失败：{error}")),
                }
            }
            BackendEvent::DownloadStarted(job) => {
                if self.download.get_untracked().is_none() {
                    self.download.set(Some(job));
                }
            }
            BackendEvent::JobUpdated(job) => {
                self.download.set(Some(job));
            }
            BackendEvent::PrepareFinished { result } => {
                if let Err(error) = result {
                    let already_shown = self
                        .prepare
                        .get_untracked()
                        .is_some_and(|prepare| prepare.error.is_some());
                    if !already_shown {
                        self.notify(ToastTone::Error, format!("没有准备好 DDNet：{error}"));
                    }
                }
            }
            BackendEvent::OperationSucceeded { message } => {
                self.notify(ToastTone::Success, message);
            }
            BackendEvent::OperationFailed { message } => {
                self.notify(ToastTone::Error, message);
            }
            BackendEvent::Fatal(message) => {
                self.fatal.set(Some(message));
                self.phase.set(UiPhase::Fatal);
            }
        }
    }

    /// 处理业务事件总线事件。
    fn handle_app_event(&self, event: AppEvent) {
        match event {
            AppEvent::ScanProgress(progress) => self.apply_scan_progress(progress),
            AppEvent::DownloadProgress(job) => {
                self.download.set(Some(job));
            }
            AppEvent::DownloadCompleted(job) => {
                self.download.set(Some(job));
                self.notify(
                    ToastTone::Success,
                    "下载与校验完成，可以安装更新。".to_string(),
                );
            }
            AppEvent::DownloadFailed(job) => {
                let canceled = job.status == crate::models::DownloadJobStatus::Canceled;
                let message = if canceled {
                    "已取消下载，临时文件已清理。".to_string()
                } else {
                    format!(
                        "下载失败：{}",
                        job.error.as_deref().unwrap_or("未知网络错误")
                    )
                };
                self.download.set(Some(job));
                self.notify(
                    if canceled {
                        ToastTone::Info
                    } else {
                        ToastTone::Error
                    },
                    message,
                );
            }
            AppEvent::VerifyProgress { .. } => {}
            AppEvent::InstallProgress(job_id) => {
                if self
                    .download
                    .get_untracked()
                    .is_some_and(|job| job.id == job_id)
                {
                    self.download.update(|slot| {
                        if let Some(job) = slot {
                            job.status = crate::models::DownloadJobStatus::Installing;
                        }
                    });
                }
            }
            AppEvent::InstallCompleted(job) => {
                self.download.set(Some(job));
                self.refresh();
            }
            AppEvent::InstallFailed(job) => {
                self.download.set(Some(job));
                self.refresh();
            }
            AppEvent::PrepareProgress(progress) => {
                let ui = PrepareUi::from(*progress);
                if ui.done {
                    if let Some(error) = &ui.error {
                        self.notify(ToastTone::Error, error.clone());
                    } else if ui.client_ready {
                        self.notify(
                            ToastTone::Success,
                            "DDNet 已就绪，进入主界面后就能启动。".to_string(),
                        );
                    }
                }
                self.prepare.set(Some(ui));
            }
            AppEvent::ClientExited {
                client_installation_id,
            } => {
                self.refresh();
                let settings = self.snapshot.get_untracked().settings;
                if settings.exit_game_show_launcher {
                    super::window_ops::show_main_window();
                }
                let name = client_installation_id
                    .as_deref()
                    .and_then(|id| {
                        self.snapshot
                            .get_untracked()
                            .clients
                            .into_iter()
                            .find(|client| client.id == id)
                    })
                    .map(|client| client.display_name)
                    .unwrap_or_else(|| "游戏".to_string());
                self.notify(ToastTone::Info, format!("{name} 已退出。"));
            }
        }
    }

    /// 将扫描进度事件折叠到视图模型。
    fn apply_scan_progress(&self, progress: ScanProgress) {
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
                        crate::service::events::ScanPhase::Priority => {
                            "正在扫描常见安装位置…".to_string()
                        }
                        crate::service::events::ScanPhase::Fallback => {
                            "常见位置未发现，正在扩展全盘扫描…".to_string()
                        }
                    };
                });
            }
            ScanProgress::Backend(event) => match event {
                ntfs_search::ProgressEvent::DriveStarted { root, .. } => {
                    let root_text = root.to_string_lossy().to_string();
                    self.scan.update(|scan| {
                        scan.running = true;
                        scan.root = root_text.clone();
                        scan.note = format!("正在扫描 {root_text}");
                    });
                }
                ntfs_search::ProgressEvent::EntriesFound { found } => {
                    self.scan.update(|scan| {
                        scan.running = true;
                        scan.found = found;
                    });
                }
                ntfs_search::ProgressEvent::DriveCompleted {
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
                        scan.note = format!("{root_text} 完成，累计发现 {} 个候选", scan.found);
                    });
                }
                ntfs_search::ProgressEvent::BackendDowngraded { root, reason, .. } => {
                    let root_text = root.to_string_lossy().to_string();
                    self.scan.update(|scan| {
                        scan.running = true;
                        scan.root = root_text.clone();
                        scan.note = format!("{root_text} 改用兼容扫描方式：{reason}");
                    });
                }
                ntfs_search::ProgressEvent::ScanLimitHit { limit_kind, limit } => {
                    self.scan.update(|scan| {
                        scan.running = true;
                        scan.note =
                            format!("达到扫描上限（{limit_kind:?}：{limit}），将使用已有结果。");
                    });
                }
                ntfs_search::ProgressEvent::DriveSkipped { root, reasons } => {
                    let root_text = root.to_string_lossy().to_string();
                    self.scan.update(|scan| {
                        scan.running = true;
                        scan.root = root_text.clone();
                        scan.note = format!("跳过 {root_text}：{}", reasons.join("；"));
                    });
                }
                ntfs_search::ProgressEvent::EntryError { error, .. } => {
                    self.scan.update(|scan| {
                        scan.note = format!("部分条目读取失败：{error}");
                    });
                }
            },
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
        self.request(BackendRequest::ScanClients {
            options: ScanClientInstallationsOptions::default(),
        });
    }

    /// 发送取消扫描请求。
    pub fn cancel_scan(&self) {
        self.scan.update(|scan| {
            scan.note = "正在取消扫描，等待文件句柄释放…".to_string();
        });
        self.request(BackendRequest::CancelScan);
    }

    /// 打开添加客户端目录弹窗。
    pub fn open_add_dialog(&self) {
        self.add_dialog_path.set(String::new());
        self.add_dialog_default.set(false);
        self.validate_result.set(None);
        self.validating.set(false);
        self.show_add_dialog.set(true);
        self.play_modal_enter();
    }

    /// 校验添加弹窗里的目录。
    pub fn validate_add_dialog(&self) {
        let path = self.add_dialog_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写 DDNet 客户端目录。".to_string());
            return;
        }
        self.validate_result.set(None);
        self.validating.set(true);
        self.request(BackendRequest::ValidateDir { path });
    }

    /// 保存添加弹窗里的客户端。
    pub fn save_add_dialog(&self) {
        let path = self.add_dialog_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写 DDNet 客户端目录。".to_string());
            return;
        }
        let is_default = self.add_dialog_default.get_untracked();
        self.request(BackendRequest::UpsertClient { path, is_default });
        self.show_add_dialog.set(false);
    }

    /// Locate 页校验已有目录。
    pub fn validate_locate_dir(&self) {
        let path = self.locate_path.get_untracked().trim().to_string();
        if path.is_empty() {
            self.notify(ToastTone::Error, "请先填写已有 DDNet 目录。".to_string());
            return;
        }
        self.validate_result.set(None);
        self.validating.set(true);
        self.request(BackendRequest::ValidateDir { path });
    }

    /// Locate 页保存已有目录并前进。
    pub fn save_locate_dir(&self) {
        let path = self.locate_path.get_untracked().trim().to_string();
        self.request(BackendRequest::UpsertClient {
            path,
            is_default: true,
        });
        let state = self.launcher.get_untracked();
        if state.onboarding_step == crate::onboarding::OnboardingStep::Locate {
            self.update_launcher(|state| state.advance());
            self.enter_tour_page();
        }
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
            super::window_ops::quit_app();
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
                super::window_ops::minimize_main_window();
            }
            "ask" => {
                self.close_confirm.set(true);
                self.play_modal_enter();
            }
            _ => super::window_ops::quit_app(),
        }
    }
}
