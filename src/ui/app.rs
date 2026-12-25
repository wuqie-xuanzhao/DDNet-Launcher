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
    start_event_loop(ctx.clone(), events);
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
        .content(move || app_window_content(ctx_window.clone()))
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

fn app_window_content(ctx: UiCtx) -> View {
    ctx.install_window_hooks();
    let ctx_view = ctx.clone();
    // 关闭/最小化向中心轻幅收缩：只缩小 8%，避免硬矩形裁剪观感与文字栅格化抖动。
    // 最小化/隐藏路径不做透明度淡入淡出——透明窗口淡入会先透出桌面，恢复时看起来像闪屏；
    // 仅真正退出应用时才淡出到透明。
    let collapse = ctx.collapse_progress;
    let exiting = ctx.exiting;
    view()
        .size_full()
        .overflow_hidden()
        .origin_center()
        .scale(move || 1.0 - 0.08 * collapse.get())
        .opacity(move || {
            if !exiting.get() {
                return 1.0;
            }
            let visible = (1.0 - collapse.get()).clamp(0.0, 1.0);
            visible * visible * (3.0 - 2.0 * visible)
        })
        .child(
            view().size_full().flex().flex_col().child(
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
                    .child(dialogs::overlay_layer(&ctx)),
            ),
        )
}

fn start_event_loop(ctx: UiCtx, events: Rc<RefCell<Receiver<BackendEvent>>>) {
    let last_playtime_check = Rc::new(RefCell::new(Instant::now()));
    let last_clock_minute = Rc::new(RefCell::new(local_clock_key()));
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

fn maybe_auto_check_update(ctx: &UiCtx) {
    let snapshot = ctx.snapshot.get_untracked();
    if !snapshot.settings.auto_check_updates {
        return;
    }
    let Some(client) = snapshot.default_client else {
        return;
    };
    let launcher = ctx.launcher.get_untracked();
    let request_id = ctx.client_update_seq.with(|seq| {
        *seq += 1;
        *seq
    });
    ctx.channel.set("stable".to_string());
    ctx.pending_update_target
        .set(Some((client.id.clone(), "stable".to_string())));
    ctx.update_checking.set(true);
    ctx.request(BackendRequest::CheckClientUpdate {
        request_id,
        request: CheckClientUpdateRequest {
            client_id: client.client_id.clone(),
            client_installation_id: Some(client.id.clone()),
            channel: "stable".to_string(),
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
