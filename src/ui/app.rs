//! 应用根组件：启动加载、阶段切换、事件轮询与全局弹层。

use super::backend_bridge::BackendEvent;
use super::state::{Page, UiCtx, UiPhase};
use super::theme::*;
use super::{dialogs, onboarding, shell, splash, titlebar};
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
use std::time::{Duration, Instant};

const MIN_SPLASH_SECONDS: f32 = 0.7;
const SPLASH_RAMP_SECONDS: f32 = 0.65;
const TOAST_VISIBLE_SECONDS: u64 = 4;

/// 应用根组件：声明主窗口，并在窗口内容里渲染界面。
#[component]
pub(crate) fn AppRoot() -> impl IntoElement {
    let launcher_state = LauncherState::load(&paths::launcher_state_path());
    let (ctx, events) = UiCtx::new(launcher_state);
    let splash_started = Instant::now();
    let splash_ready = signal(false);
    let splash_progress = signal(0.0f32);
    let splash_stage = signal("正在读取本地状态…".to_string());
    start_event_loop(
        ctx.clone(),
        events,
        splash_started,
        splash_ready,
        splash_progress,
        splash_stage,
    );
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    title_bar.height = Some(px(titlebar::TITLE_BAR_HEIGHT));
    title_bar.controls = TitleBarControls::App;
    let mut attributes = WindowAttributes::default();
    attributes.title = Some("DDNet Manager".to_string());
    attributes.title_bar = Some(title_bar);
    attributes.frame = Some(WindowFrameStyle::None);
    attributes.transparent = Some(false);
    attributes.shadow = Some(true);
    attributes.resizable = Some(true);
    attributes.close_on_press = Some(false);
    attributes.min_size = Some(Some(size(px(1024.0), px(640.0))));
    let ctx_window = ctx.clone();
    let ctx_close = ctx.clone();
    app_window()
        .id("main")
        .title("DDNet Manager")
        .default_size(size(px(1280.0), px(720.0)))
        .attributes(attributes)
        .on_close_press(move |_| {
            ctx_close.request_close();
        })
        .content(move || app_window_content(ctx_window.clone(), splash_progress, splash_stage))
}

fn app_window_content(
    ctx: UiCtx,
    splash_progress: Signal<f32>,
    splash_stage: Signal<String>,
) -> View {
    let ctx_view = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .relative()
        .bg(BG)
        .font_family(FONT_BODY)
        .text_color(TEXT)
        .overflow_hidden()
        .child(titlebar::title_bar_view(&ctx))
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
                        UiPhase::Splash => splash::splash_view(splash_progress, splash_stage),
                        UiPhase::Fatal => splash::fatal_view(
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
        .children(titlebar::resize_edges())
        .child(dialogs::overlay_layer(&ctx))
}

fn start_event_loop(
    ctx: UiCtx,
    events: Rc<RefCell<Receiver<BackendEvent>>>,
    splash_started: Instant,
    splash_ready: Signal<bool>,
    splash_progress: Signal<f32>,
    splash_stage: Signal<String>,
) {
    set_interval(Duration::from_millis(40), move || {
        drain_events(&ctx, &events, splash_ready);
        expire_toast(&ctx);
        tick_splash(
            &ctx,
            splash_started,
            splash_ready,
            splash_progress,
            splash_stage,
        );
    });
}

fn drain_events(
    ctx: &UiCtx,
    events: &Rc<RefCell<Receiver<BackendEvent>>>,
    splash_ready: Signal<bool>,
) {
    let receiver = events.borrow_mut();
    for _ in 0..160 {
        match receiver.try_recv() {
            Ok(event) => {
                if matches!(event, BackendEvent::Snapshot(_)) {
                    splash_ready.set(true);
                }
                ctx.handle_event(event);
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                if ctx.phase.get_untracked() != UiPhase::Fatal {
                    let message = "后台服务已停止，请重新启动启动器。".to_string();
                    ctx.fatal.set(Some(message.clone()));
                    ctx.phase.set(UiPhase::Fatal);
                }
                break;
            }
        }
    }
}

fn expire_toast(ctx: &UiCtx) {
    if ctx.toast.get_untracked().is_none() {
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

fn tick_splash(
    ctx: &UiCtx,
    started: Instant,
    ready_flag: Signal<bool>,
    progress: Signal<f32>,
    stage: Signal<String>,
) {
    if ctx.phase.get_untracked() != UiPhase::Splash {
        return;
    }
    let elapsed = started.elapsed().as_secs_f32();
    let ready = ready_flag.get_untracked();
    let target: f32 = if ready { 1.0 } else { 0.58 };
    let allowed = (elapsed / SPLASH_RAMP_SECONDS).clamp(0.0, 1.0);
    let shown = target.min(allowed);
    progress.set(shown);
    if ready {
        stage.set("准备界面…".to_string());
    } else if elapsed < 0.25 {
        stage.set("正在读取本地状态…".to_string());
    } else {
        stage.set("正在加载客户端数据库…".to_string());
    }
    if ready && elapsed >= MIN_SPLASH_SECONDS {
        finish_splash(ctx);
    }
}

fn finish_splash(ctx: &UiCtx) {
    if ctx.fatal.get_untracked().is_some() {
        ctx.phase.set(UiPhase::Fatal);
        return;
    }
    let mut state = ctx.launcher.get_untracked();
    if state.onboarding_pending() {
        let step = if state.needs_offer() {
            state.enter_offer();
            if let Err(error) = state.save(&paths::launcher_state_path()) {
                ctx.notify(
                    super::state::ToastTone::Error,
                    format!("保存首次引导状态失败：{error}"),
                );
            }
            ctx.launcher.set(state);
            OnboardingStep::Offer
        } else {
            state.onboarding_step
        };
        ctx.phase.set(UiPhase::Onboarding);
        if step == OnboardingStep::Locate {
            let target = ctx.prepare_target.get_untracked();
            ctx.request(super::backend_bridge::BackendRequest::ProbeDisk { path: target });
        }
        return;
    }
    ctx.phase.set(UiPhase::Main);
    ctx.page.set(Page::Home);
    maybe_auto_check_update(ctx);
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
    ctx.update_checking.set(true);
    ctx.request(super::backend_bridge::BackendRequest::CheckClientUpdate {
        request: CheckClientUpdateRequest {
            client_id: client.client_id.clone(),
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
