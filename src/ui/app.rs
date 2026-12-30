//! 应用根组件：即时进入界面、顶层阶段切换、事件轮询与全局弹层。

use super::backend_bridge::{BackendEvent, BackendRequest};
use super::state::{Page, ToastTone, UiCtx, UiPhase};
use super::theme::*;
use super::{dialogs, fatal, onboarding, shell, titlebar, tray};
use crate::models::CheckClientUpdateRequest;
use crate::onboarding::{LauncherState, OnboardingStep};
use crate::paths;
use nsh_core::desktop::{
    TitleBarControls, TitleBarOptions, TitleBarStyle, WindowAttributes, WindowFrameStyle,
};
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Once;
use std::time::{Duration, Instant};

const TOAST_VISIBLE_SECONDS: u64 = 4;

/// 应用根组件：声明主窗口，并在窗口内容里渲染界面。
/// 注册随包内嵌的 MiSans 字体子集；首次进入界面时执行一次。
fn ensure_bundled_fonts() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| {
        drop(register_font(
            include_bytes!("../../assets/fonts/MiSans-Regular.ttf").as_slice(),
        ));
        drop(register_font(
            include_bytes!("../../assets/fonts/MiSans-Medium.ttf").as_slice(),
        ));
        drop(register_font(
            include_bytes!("../../assets/fonts/MiSans-Semibold.ttf").as_slice(),
        ));
        drop(register_font(
            include_bytes!("../../assets/fonts/MiSans-Bold.ttf").as_slice(),
        ));
    });
}

#[component]
pub(crate) fn AppRoot() -> impl IntoElement {
    ensure_bundled_fonts();
    let mut launcher_state = LauncherState::load(&paths::launcher_state_path());
    set_color_scheme(if launcher_state.light_mode {
        Appearance::Light
    } else {
        Appearance::Dark
    });
    let mut save_error: Option<String> = None;
    let initial_phase = if launcher_state.onboarding_pending() {
        if launcher_state.needs_offer() {
            launcher_state.enter_offer();
            if let Err(error) = launcher_state.save(&paths::launcher_state_path()) {
                save_error = Some(format!("保存首次引导状态失败：{error}"));
            }
        }
        UiPhase::Onboarding
    } else {
        UiPhase::Main
    };
    let initial_step = launcher_state.onboarding_step;
    let (ctx, events) = UiCtx::new(launcher_state);
    ctx.phase.set(initial_phase);
    super::state::register_active_ctx(ctx.clone());
    if let Some(error) = save_error {
        ctx.notify(ToastTone::Error, error);
    }
    prepare_initial_step(&ctx, initial_phase, initial_step);
    tray::install_tray();
    let fps = signal(0.0f32);
    start_event_loop(ctx.clone(), events, fps);
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    title_bar.height = Some(px(titlebar::TITLE_BAR_HEIGHT));
    title_bar.controls = TitleBarControls::App;
    let mut attributes = WindowAttributes::default();
    attributes.title = Some("DDNet Launcher".to_string());
    attributes.title_bar = Some(title_bar);
    attributes.frame = Some(WindowFrameStyle::None);
    attributes.transparent = Some(true);
    attributes.shadow = Some(true);
    attributes.resizable = Some(true);
    attributes.close_on_press = Some(false);
    attributes.min_size = Some(Some(size(px(1024.0), px(640.0))));
    let ctx_window = ctx.clone();
    let ctx_close = ctx.clone();
    app_window()
        .id("main")
        .restore_bounds(true)
        .title("DDNet Launcher")
        .default_size(size(px(1280.0), px(720.0)))
        .attributes(attributes)
        .on_close_press(move |_| {
            ctx_close.request_close();
        })
        .content(move || app_window_content(ctx_window.clone(), fps))
}

fn prepare_initial_step(ctx: &UiCtx, phase: UiPhase, step: OnboardingStep) {
    if phase != UiPhase::Onboarding {
        return;
    }
    if step == OnboardingStep::Locate {
        let target = ctx.prepare_target.get_untracked();
        ctx.request(BackendRequest::ProbeDisk { path: target });
    } else if step == OnboardingStep::Tour {
        ctx.go_to_page(match ctx.launcher.get_untracked().tour_stop {
            crate::onboarding::TourStop::Home => Page::Home,
            crate::onboarding::TourStop::Clients => Page::Clients,
            crate::onboarding::TourStop::Updates => Page::Updates,
            crate::onboarding::TourStop::Settings => Page::Settings,
        });
    }
}

fn app_window_content(ctx: UiCtx, fps: Signal<f32>) -> View {
    ctx.install_window_hooks();
    let ctx_view = ctx.clone();
    // 关闭/最小化向窗口中心收缩到原点：先由应用播放完整缩放，再执行隐藏/最小化。
    // 最小化/隐藏路径不做透明度淡入淡出——透明窗口淡入会先透出桌面，恢复时看起来像闪屏；
    // 仅真正退出应用时才淡出到透明。
    let collapse = ctx.collapse_progress;
    let exiting = ctx.exiting;
    view()
        .size_full()
        .overflow_hidden()
        .opacity(move || {
            if !exiting.get() {
                return 1.0;
            }
            let visible = (1.0 - collapse.get()).clamp(0.0, 1.0);
            visible * visible * (3.0 - 2.0 * visible)
        })
        .child(
            view()
                .size_full()
                .flex()
                .flex_col()
                .relative()
                .font_family(FONT_BODY)
                .text_color(TEXT)
                .overflow_hidden()
                .window_drag(false)
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .relative()
                        .child(dynamic(move || -> Vec<AnyElement> {
                            let phase = ctx_view.phase.get();
                            let page = match phase {
                                UiPhase::Fatal => fatal::fatal_view(
                                    ctx_view
                                        .fatal
                                        .get()
                                        .unwrap_or_else(|| "未知初始化错误".to_string()),
                                ),
                                UiPhase::Onboarding => onboarding::onboarding_view(&ctx_view),
                                UiPhase::Main => shell::shell_view(&ctx_view),
                            };
                            vec![page.into_element()]
                        })),
                )
                .child(titlebar::panel_drag_region())
                .child(titlebar::title_bar_view(&ctx))
                .children(titlebar::resize_edges())
                .child(dialogs::overlay_layer(&ctx))
                .child(fps_overlay(fps)),
        )
}

fn start_event_loop(ctx: UiCtx, events: Rc<RefCell<Receiver<BackendEvent>>>, fps: Signal<f32>) {
    let owner = ctx.root_owner;
    owner.run(move || start_fps_meter(fps));
    let last_playtime_check = Rc::new(RefCell::new(Instant::now()));
    let last_clock_minute = Rc::new(RefCell::new(local_clock_key()));
    // 窗口过程线程只负责投递命令；引擎线程每帧取出，保证任务栏最小化/恢复动画及时启动。
    let ctx_window_commands = ctx.clone();
    set_interval(Duration::from_millis(16), move || {
        ctx_window_commands.pump_window_commands();
    });
    set_interval(Duration::from_millis(40), move || {
        drain_events(&ctx, &events);
        let lightweight = ctx.background_lightweight.get_untracked();
        if !lightweight {
            expire_toast(&ctx);
            refresh_playtime_snapshot(&ctx, &last_playtime_check, &last_clock_minute);
        }
        tray::poll_menu();
    });
}

/// 顶层的 FPS 调试浮层：只显示实时帧率，不接收指针事件。
fn fps_overlay(fps: Signal<f32>) -> View {
    view()
        .absolute()
        .top(px(10.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(200)
        .flex()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .window_drag(false)
        .child(
            view()
                .h(px(24.0))
                .px(px(10.0))
                .rounded_full()
                .bg(POPUP.opacity(0.84))
                .border(px(BORDER_WIDTH))
                .border_color(BORDER)
                .flex()
                .items_center()
                .child(
                    text(move || {
                        let value = fps.get();
                        if value > 0.0 {
                            format!("FPS {value:.0}")
                        } else {
                            "FPS --".to_string()
                        }
                    })
                    .font_family(FONT_MONO)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT_SOFT),
                ),
        )
}

impl FpsCounter {
    /// 创建以 `now` 为起点的帧率采样状态。
    fn new(now: Instant) -> Self {
        Self {
            frames: 0,
            sampled_at: now,
            last_frame_at: now,
        }
    }

    /// 记录一次帧回调，达到采样周期时返回当前平均 FPS。
    ///
    /// 最小化/隐藏会让 rAF 暂停；恢复后的首帧间隔明显大于正常刷新间隔，
    /// 此时重置基准而不把暂停时长计入平均帧率。
    fn on_frame(&mut self, now: Instant) -> Option<f32> {
        let gap = now.saturating_duration_since(self.last_frame_at);
        self.last_frame_at = now;
        if gap > Duration::from_millis(120) {
            self.frames = 0;
            self.sampled_at = now;
            return None;
        }
        self.frames = self.frames.saturating_add(1);
        let elapsed = now.saturating_duration_since(self.sampled_at);
        if elapsed >= Duration::from_secs(2) {
            self.frames = 0;
            self.sampled_at = now;
            None
        } else if elapsed >= Duration::from_millis(500) {
            let value = self.frames as f32 / elapsed.as_secs_f32().max(0.001);
            self.frames = 0;
            self.sampled_at = now;
            Some(value)
        } else {
            None
        }
    }
}

/// 统计实际动画帧回调的帧率状态。
struct FpsCounter {
    /// 当前采样窗口内的帧回调计数。
    frames: u32,
    /// 当前采样窗口的起始时间。
    sampled_at: Instant,
    /// 上一次帧回调时间，用于跳过长间隔（最小化/隐藏后的恢复）。
    last_frame_at: Instant,
}

/// 启动基于 `requestAnimationFrame` 的帧率采样。
fn start_fps_meter(fps: Signal<f32>) {
    let counter = Rc::new(RefCell::new(FpsCounter::new(Instant::now())));
    request_animation_frame(move |_| drive_fps_meter(fps, counter));
}

/// 每个动画帧累加计数，每 500ms 输出一次平均 FPS；窗口隐藏或最小化造成长间隔时重置基准。
fn drive_fps_meter(fps: Signal<f32>, counter: Rc<RefCell<FpsCounter>>) {
    if let Some(value) = counter.borrow_mut().on_frame(Instant::now()) {
        fps.set(value);
    }
    let next = counter;
    request_animation_frame(move |_| drive_fps_meter(fps, next));
}

/// 游玩进行中、跨过本地午夜或分钟变化时定期刷新快照，让首页日期、短句与相对时间保持更新。
fn refresh_playtime_snapshot(
    ctx: &UiCtx,
    last_check: &Rc<RefCell<Instant>>,
    last_clock_minute: &Rc<RefCell<String>>,
) {
    let due = last_check.borrow().elapsed() >= Duration::from_secs(20);
    if !due {
        return;
    }
    *last_check.borrow_mut() = Instant::now();
    let clock_key = local_clock_key();
    let minute_changed = *last_clock_minute.borrow() != clock_key;
    if minute_changed {
        *last_clock_minute.borrow_mut() = clock_key.clone();
        let next_tick = ctx.clock_tick.get_untracked().wrapping_add(1);
        ctx.clock_tick.set(next_tick);
    }
    let snapshot = ctx.snapshot.get_untracked();
    let active = snapshot.playtime.active.is_some();
    let local_day = clock_key.get(0..10).unwrap_or_default();
    let day_changed = !snapshot.playtime.today.is_empty() && snapshot.playtime.today != local_day;
    let read_failed = ctx.snapshot_seen.with(|seen| *seen) && snapshot.playtime.today.is_empty();
    if active || day_changed || read_failed || minute_changed {
        ctx.refresh();
    }
}

fn local_clock_key() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute()
    )
}

fn drain_events(ctx: &UiCtx, events: &Rc<RefCell<Receiver<BackendEvent>>>) {
    let receiver = events.borrow_mut();
    for _ in 0..160 {
        match receiver.try_recv() {
            Ok(event) => {
                let is_snapshot = matches!(event, BackendEvent::Snapshot(_));
                ctx.handle_event(event);
                if is_snapshot && !ctx.snapshot_seen.with(|seen| *seen) {
                    ctx.snapshot_seen.with(|seen| *seen = true);
                    ctx.request(BackendRequest::LoadAppUpdateState);
                    if ctx.phase.get_untracked() == UiPhase::Main {
                        maybe_auto_check_update(ctx);
                    }
                }
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                if ctx.phase.get_untracked() != UiPhase::Fatal {
                    let message = "后台服务已停止，请重新启动启动器。".to_string();
                    ctx.fatal.set(Some(message));
                    ctx.phase.set(UiPhase::Fatal);
                }
                break;
            }
        }
    }
}

fn expire_toast(ctx: &UiCtx) {
    let Some(toast) = ctx.toast.get_untracked() else {
        return;
    };
    // 错误提示不自动消失，避免用户错过失败原因；点击提示条可手动关闭。
    if toast.tone == ToastTone::Error {
        return;
    }
    let expired = ctx
        .toast_at
        .with(|slot| slot.is_some_and(|at| at.elapsed().as_secs() >= TOAST_VISIBLE_SECONDS));
    if expired {
        ctx.toast.set(None);
        ctx.toast_at.with(|slot| *slot = None);
    }
}

thread_local! {
    /// 启动自动检查队列：按安装记录 ID 顺序逐个检查所有 `OnStartup` 受管实例。
    static STARTUP_CHECK_QUEUE: std::cell::RefCell<std::collections::VecDeque<String>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

fn maybe_auto_check_update(ctx: &UiCtx) {
    let snapshot = ctx.snapshot.get_untracked();
    if !snapshot.settings.auto_check_updates {
        return;
    }
    let default_id = snapshot
        .default_client
        .as_ref()
        .map(|client| client.id.clone());
    let mut queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    if let Some(id) = default_id {
        if snapshot.clients.iter().any(|client| {
            client.id == id
                && client.manager_owned
                && client.auto_update_policy.check == crate::models::UpdateCheckPolicy::OnStartup
        }) {
            queue.push_back(id);
        }
    }
    for client in &snapshot.clients {
        if client.manager_owned
            && client.auto_update_policy.check == crate::models::UpdateCheckPolicy::OnStartup
            && !queue.contains(&client.id)
        {
            queue.push_back(client.id.clone());
        }
    }
    STARTUP_CHECK_QUEUE.with(|slot| *slot.borrow_mut() = queue);
    advance_startup_checks(ctx);
}

/// 启动后逐个检查剩余 `OnStartup` 实例；由更新检查完成事件推进。
pub(crate) fn advance_startup_checks(ctx: &UiCtx) {
    if !ctx.snapshot.get_untracked().settings.auto_check_updates {
        STARTUP_CHECK_QUEUE.with(|slot| slot.borrow_mut().clear());
        return;
    }
    if ctx.update_checking.get_untracked() || ctx.pending_update_target.get_untracked().is_some() {
        return;
    }
    loop {
        let next = STARTUP_CHECK_QUEUE.with(|slot| slot.borrow_mut().pop_front());
        let Some(id) = next else {
            return;
        };
        let snapshot = ctx.snapshot.get_untracked();
        if let Some(client) = snapshot.clients.into_iter().find(|client| client.id == id) {
            start_auto_check_update(ctx, &client, "stable");
            return;
        }
    }
}

/// 进入更新页时对“定时检查”策略的所选客户端补一次检查。
pub(crate) fn maybe_auto_check_scheduled_update(ctx: &UiCtx) {
    let snapshot = ctx.snapshot.get_untracked();
    if !snapshot.settings.auto_check_updates
        || ctx.update_checking.get_untracked()
        || ctx.update_result.get_untracked().is_some()
    {
        return;
    }
    let Some(client) = ctx.selected_updates_client() else {
        return;
    };
    if client.auto_update_policy.check != crate::models::UpdateCheckPolicy::Scheduled {
        return;
    }
    let channel = if crate::client_catalog::normalize_client_id(&client.client_id) == "qmclient" {
        ctx.channel.get_untracked()
    } else {
        "stable".to_string()
    };
    start_auto_check_update(ctx, &client, &channel);
}

fn start_auto_check_update(ctx: &UiCtx, client: &crate::models::ClientInstallation, channel: &str) {
    let snapshot = ctx.snapshot.get_untracked();
    let launcher = ctx.launcher.get_untracked();
    let request_id = ctx.client_update_seq.with(|seq| {
        *seq += 1;
        *seq
    });
    ctx.pending_update_target
        .set(Some((client.id.clone(), channel.to_string())));
    ctx.update_checking.set(true);
    ctx.request(BackendRequest::CheckClientUpdate {
        request_id,
        request: CheckClientUpdateRequest {
            client_id: client.client_id.clone(),
            client_installation_id: Some(client.id.clone()),
            channel: channel.to_string(),
            manifest_url: if launcher.manifest_url.trim().is_empty() {
                None
            } else {
                Some(launcher.manifest_url.trim().to_string())
            },
            platform: None,
            network_route: snapshot.settings.network_route.clone(),
            use_manifest_source: launcher.use_manifest_source,
        },
    });
}

#[cfg(test)]
mod tests;
