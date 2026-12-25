//! UI 动效：窗口收起/恢复；页面、弹窗、Toast 与托盘菜单即时呈现。
use super::{Toast, ToastTone, UiCtx};
use crate::ui::{theme, window_ops};
use nsh_core::prelude::*;
use std::time::{Duration, Instant};

/// 按共用的 cubic-bezier 缓动计算窗口收起/展开进度；0 → 1 即先快后慢。
fn window_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let Easing::Bezier(x1, y1, x2, y2) = easing else {
        return t;
    };
    // x(u) 单调递增，二分求出参数 u 使 x(u)=t，再按同一 u 计算 y(u)。
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    for _ in 0..18 {
        let u = (low + high) * 0.5;
        let inv = 1.0 - u;
        let x = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u;
        if x < t {
            low = u;
        } else {
            high = u;
        }
    }
    let u = (low + high) * 0.5;
    let inv = 1.0 - u;
    3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
}

impl UiCtx {
    /// 以应用根所有者延后执行回调，避免触发源（如关闭弹窗）被销毁时定时器被取消。
    fn schedule_timeout(&self, delay: Duration, f: impl FnOnce() + 'static) {
        let owner = self.root_owner;
        owner.run(|| {
            spawn(async move {
                timer(delay).await;
                owner.run(f);
            });
        });
    }

    /// 显示提示条（即时出现，不播放弹跳动画）。
    pub fn notify(&self, tone: ToastTone, message: impl Into<String>) {
        self.toast.set(Some(Toast {
            message: message.into(),
            tone,
        }));
        self.toast_at.with(|slot| *slot = Some(Instant::now()));
    }

    /// 安装主窗口首次可见时的前置钩子，并接管系统最小化/恢复动画。
    pub fn install_window_hooks(&self) {
        let installed = self.window_hooks.with(|flag| {
            if *flag {
                return false;
            }
            *flag = true;
            true
        });
        if !installed {
            return;
        }
        let window = nsh_core::element::desktop::current_window();
        let ctx = self.clone();
        let previous_minimized = stored(None::<bool>);
        effect(move || {
            let Some(state) = window.state() else {
                return;
            };
            let last_minimized = previous_minimized.replace(Some(state.minimized));
            let backgrounded = !state.visible || state.minimized;
            if ctx.background_lightweight.get_untracked() != backgrounded {
                ctx.background_lightweight.set(backgrounded);
                if !backgrounded {
                    if ctx.toast.get_untracked().is_some() {
                        // 后台产生的当前提示在恢复前台后重新计时，避免立即过期。
                        ctx.toast_at.with(|slot| *slot = Some(Instant::now()));
                    }
                    // 回到前台后补一次快照，补上后台期间跳过的时钟与游玩时长刷新。
                    ctx.refresh();
                }
            }
            if backgrounded {
                return;
            }
            let first = ctx.window_shown_once.with(|flag| {
                if *flag {
                    return false;
                }
                *flag = true;
                true
            });
            if first {
                // 关闭 DWM 原生最小化/恢复过渡并截获任务栏最小化，改由应用自身的中心缩放动画接管。
                window_ops::prepare_main_window_animation();
                if !state.focused {
                    window_ops::focus_main_window();
                }
            }
            // 任务栏最小化恢复：若此前由应用动画收起，则从中心以同一贝塞尔缓动反向展开；
            // 不在恢复后强行重置进度，避免先把窗口闪成透明再淡入。
            if last_minimized == Some(true)
                && !ctx.exiting.get_untracked()
                && ctx.collapse_progress.get_untracked() > 0.01
            {
                ctx.play_reveal_from_center_motion();
            }
        });
        let ctx_focus = self.clone();
        self.schedule_timeout(Duration::from_millis(600), move || {
            if !ctx_focus.window_shown_once.with(|flag| *flag) {
                ctx_focus.window_shown_once.with(|flag| *flag = true);
                window_ops::focus_main_window();
            }
        });
    }

    /// 播放窗口向中心收缩淡出动画后退出应用。
    pub fn quit_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.exiting.set(true);
        self.cancel_motion();
        if !theme::motion_enabled() {
            self.cancel_motion();
            self.apply_collapse_scale(self.collapse_progress.get_untracked());
            window_ops::quit_app();
            return;
        }
        let from = self.collapse_progress.get_untracked();
        self.start_progress_motion(from, 1.0, window_ops::quit_app);
    }

    /// 取消进行中的收起/恢复动画驱动；旧帧回调会因代次不匹配自动失效。
    fn cancel_motion(&self) {
        self.motion_gen.with(|slot| {
            *slot = slot.wrapping_add(1);
        });
        self.motion_busy.set(false);
    }

    /// 开启新动画代次，使旧的帧回调与完成回调失效并返回新代次。
    fn begin_motion(&self) -> u64 {
        let gen = self.motion_gen.with(|slot| {
            *slot = slot.wrapping_add(1);
            *slot
        });
        self.motion_busy.set(true);
        gen
    }

    /// 用 requestAnimationFrame 手动驱动进度与贝塞尔缓动，避免整窗缩放导致的文字重栅格化抖动。
    /// 打断时从当前进度继续，时长按剩余距离缩放，避免重头播放或长时间等待。
    fn start_progress_motion(&self, from: f32, to: f32, on_done: impl FnOnce() + 'static) {
        let gen = self.begin_motion();
        let duration_ms = theme::MOTION_EXIT.max(1.0);
        let duration = Duration::from_secs_f32(duration_ms / 1000.0);
        let started = Instant::now();
        self.collapse_progress.set(from);
        self.apply_collapse_scale(from);
        let frame = ProgressFrame {
            gen,
            from,
            to,
            started,
            duration_ms,
        };
        let loop_ctx = self.clone();
        request_animation_frame(move |_| {
            drive_progress_frame(loop_ctx, frame);
        });
        let ctx_done = self.clone();
        self.schedule_timeout(duration + Duration::from_millis(16), move || {
            if ctx_done.motion_gen.with(|slot| *slot) != gen {
                return;
            }
            ctx_done.collapse_progress.set(to);
            ctx_done.apply_collapse_scale(to);
            ctx_done.motion_busy.set(false);
            on_done();
        });
    }

    /// 窗口向中心收缩到原点，动画结束后执行 `finish`；重复/接续请求以新代次接管剩余动画，
    /// 旧完成回调随代次失效，避免最小化、隐藏到托盘与全屏切换互相覆盖。
    fn collapse_to_center_then(&self, finish: impl FnOnce() + 'static) {
        self.fullscreen_collapse_pending.with(|slot| *slot = false);
        if !theme::motion_enabled() {
            self.collapse_progress.set(0.0);
            self.cancel_motion();
            self.apply_collapse_scale(0.0);
            finish();
            return;
        }
        let from = self.collapse_progress.get_untracked();
        self.start_progress_motion(from, 1.0, finish);
    }

    /// 从中心以同一贝塞尔缓动展开到完整窗口，与收起动画互为反向；可随时打断未完成动画。
    fn play_reveal_from_center_motion(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.fullscreen_collapse_pending.with(|slot| *slot = false);
        if !theme::motion_enabled() {
            self.collapse_progress.set(0.0);
            self.cancel_motion();
            self.apply_collapse_scale(0.0);
            return;
        }
        let from = self.collapse_progress.get_untracked();
        if from <= 0.001 {
            // 收起刚启动、首帧尚未推进时也要作废旧代次，防止旧的收起完成回调继续执行。
            self.collapse_progress.set(0.0);
            self.cancel_motion();
            self.apply_collapse_scale(0.0);
            return;
        }
        if self.motion_busy.get_untracked() && self.motion_target.with(|slot| *slot) <= 0.001 {
            return;
        }
        self.start_progress_motion(from, 0.0, || {});
    }

    /// 播放窗口向中心收缩动画后隐藏到系统托盘。
    pub fn hide_to_tray_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.collapse_to_center_then(window_ops::hide_main_window);
    }

    /// 播放窗口向中心收缩动画后最小化到任务栏。
    pub fn minimize_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.collapse_to_center_then(window_ops::minimize_main_window);
    }

    /// 启动一次主页面交叉淡入淡出：旧页立即退到输入禁用层，新页立即挂载到顶层。
    pub(super) fn start_page_fade(&self, outgoing: Page) {
        let gen = self.page_fade_gen.with(|slot| {
            *slot = slot.wrapping_add(1);
            *slot
        });
        if !theme::motion_enabled() || self.phase.get_untracked() != UiPhase::Main {
            self.page_previous.set(None);
            self.page_fade_progress.set(1.0);
            return;
        }
        self.page_previous.set(Some(outgoing));
        self.page_fade_progress.set(0.0);
        let ctx = self.clone();
        let owner = self.root_owner;
        // 页面切换由侧栏动态项触发，该项会随 page 变化被销毁；帧回调必须挂在应用根所有者下才不会被取消。
        owner.run(move || {
            request_animation_frame(move |_| drive_page_fade(ctx, gen, Instant::now()));
        });
        let ctx_done = self.clone();
        let fallback = Duration::from_millis((theme::MOTION_PAGE as u64).saturating_add(40));
        self.schedule_timeout(fallback, move || {
            if ctx_done.page_fade_gen.with(|slot| *slot) != gen {
                return;
            }
            ctx_done.page_previous.set(None);
            ctx_done.page_fade_progress.set(1.0);
        });
    }

    /// 显示并恢复主窗口：从隐藏/最小化恢复时以与最小化相反的中心展开动画呈现；可见时仅前置。
    pub fn restore_window(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        let hidden_or_iconic = window_ops::window_hidden_or_iconic();
        let collapsing = self.motion_busy.get_untracked();
        self.cancel_motion();
        if hidden_or_iconic {
            let collapsed = self.collapse_progress.get_untracked() > 0.01;
            if collapsed {
                window_ops::show_main_window();
                self.play_reveal_from_center_motion();
            } else {
                window_ops::show_main_window();
            }
        } else if collapsing {
            window_ops::show_main_window();
            self.play_reveal_from_center_motion();
        } else {
            window_ops::show_main_window();
        }
    }
}

/// 一次窗口收起/展开动画的帧推进参数。
#[derive(Clone, Copy)]
struct ProgressFrame {
    /// 动画代次；不匹配时停止推进。
    gen: u64,
    /// 起始进度。
    from: f32,
    /// 目标进度。
    to: f32,
    /// 动画开始时间。
    started: Instant,
    /// 动画总时长（毫秒）。
    duration_ms: f32,
}

/// 推进页面交叉淡入淡出；代次变化后停止，完成后移除旧页层。
fn drive_page_fade(ctx: UiCtx, gen: u64, started: Instant) {
    if ctx.page_fade_gen.with(|slot| *slot) != gen {
        return;
    }
    let elapsed_ms = started.elapsed().as_secs_f32() * 1000.0;
    let t = (elapsed_ms / theme::MOTION_PAGE).clamp(0.0, 1.0);
    ctx.page_fade_progress.set(window_ease(t));
    if t < 1.0 {
        let next = ctx.clone();
        let owner = ctx.root_owner;
        owner.run(move || {
            request_animation_frame(move |_| drive_page_fade(next, gen, started));
        });
    } else {
        ctx.page_previous.set(None);
        ctx.page_fade_progress.set(1.0);
    }
}

/// 推进窗口收起/展开的动画帧；代次变化后立即停止。
fn drive_progress_frame(ctx: UiCtx, frame: ProgressFrame) {
    if ctx.motion_gen.with(|slot| *slot) != frame.gen {
        return;
    }
    let elapsed_ms = frame.started.elapsed().as_secs_f32() * 1000.0;
    let t = (elapsed_ms / frame.duration_ms).clamp(0.0, 1.0);
    let eased = window_ease(t);
    let progress = frame.from + (frame.to - frame.from) * eased;
    ctx.collapse_progress.set(progress);
    ctx.apply_collapse_scale(progress);
    if t < 1.0 {
        let next = ctx.clone();
        request_animation_frame(move |_| {
            drive_progress_frame(next, frame);
        });
    }
}
