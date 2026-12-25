//! UI 动效：窗口收起/恢复；页面、弹窗、Toast 与托盘菜单即时呈现。
use super::{Toast, ToastTone, UiCtx};
use crate::ui::{theme, window_ops};
use nsh_core::prelude::*;
use std::time::{Duration, Instant};

/// 按给定 cubic-bezier 控制点计算缓动进度；0 → 1。
fn bezier_ease(t: f32, easing: Easing) -> f32 {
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

/// 窗口收起/展开进度缓动：先快后慢、无回弹。
fn window_ease(t: f32) -> f32 {
    bezier_ease(t, theme::MOTION_WINDOW_EASE)
}

impl UiCtx {
    /// 把收起进度同步到窗口合成缩放：进度 0 为完整窗口，1 为收缩到中心。
    fn apply_collapse_scale(&self, progress: f32) {
        window_ops::set_window_scale((1.0 - progress).clamp(0.0, 1.0));
    }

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
        self.fullscreen_collapse_pending.with(|slot| *slot = false);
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
        self.fullscreen_collapse_pending.with(|slot| *slot = false);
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
        self.motion_target.with(|slot| *slot = to);
        let from = from.clamp(0.0, 1.0);
        let to = to.clamp(0.0, 1.0);
        let distance = (to - from).abs();
        if distance <= 0.001 {
            self.collapse_progress.set(to);
            self.apply_collapse_scale(to);
            self.motion_busy.set(false);
            on_done();
            return;
        }
        let duration_ms =
            (theme::MOTION_EXIT * distance).clamp(theme::MOTION_EXIT_MIN, theme::MOTION_EXIT);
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
        let owner = self.root_owner;
        // 关闭确认弹窗等触发源销毁后动画仍要继续，帧回调挂到应用根所有者下。
        owner.run(move || {
            request_animation_frame(move |_| drive_progress_frame(loop_ctx, frame));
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

    /// 系统直接从任务栏最小化且未经过应用补间时，将窗口记为已收起到中心点，
    /// 以便下一次任务栏/托盘恢复仍能播放展开动画。
    pub(super) fn mark_window_externally_minimized(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.cancel_motion();
        self.motion_target.with(|slot| *slot = 1.0);
        if self.collapse_progress.get_untracked() < 1.0 {
            self.collapse_progress.set(1.0);
        }
        self.apply_collapse_scale(1.0);
    }

    /// 任务栏恢复后从当前收起进度展开到完整窗口；已展开时不重复播放。
    pub(super) fn reveal_window_from_center(&self) {
        if self.collapse_progress.get_untracked() > 0.01 {
            self.play_reveal_from_center_motion();
        }
    }

    /// 处理窗口过程线程投递的最小化/恢复命令（在引擎线程执行）。
    pub(crate) fn pump_window_commands(&self) {
        for command in window_ops::drain_window_commands() {
            match command {
                window_ops::WindowCommand::MinimizeAnimated => self.minimize_with_animation(),
                window_ops::WindowCommand::RevealFromCenter => self.reveal_window_from_center(),
                window_ops::WindowCommand::MarkMinimized => {
                    self.mark_window_externally_minimized();
                }
                window_ops::WindowCommand::ToggleFullscreen => {
                    self.toggle_fullscreen_with_animation();
                }
            }
        }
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

    /// F11 全屏切换：先向中心收起，切换全屏后再从中心展开；收起途中再次触发则取消切换。
    pub fn toggle_fullscreen_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        if !theme::motion_enabled() {
            self.cancel_motion();
            self.apply_collapse_scale(self.collapse_progress.get_untracked());
            window_ops::toggle_main_fullscreen();
            return;
        }
        if self.motion_busy.get_untracked()
            && self.motion_target.with(|slot| *slot) >= 0.999
            && self.fullscreen_collapse_pending.with(|slot| *slot)
        {
            self.play_reveal_from_center_motion();
            return;
        }
        self.fullscreen_collapse_pending.with(|slot| *slot = true);
        let from = self.collapse_progress.get_untracked();
        let ctx = self.clone();
        self.start_progress_motion(from, 1.0, move || {
            ctx.fullscreen_collapse_pending.with(|slot| *slot = false);
            window_ops::toggle_main_fullscreen();
            let gen = ctx.motion_gen.with(|slot| *slot);
            let reveal_ctx = ctx.clone();
            // 等主窗口过程处理完全屏切换，再从中心展开，避免在旧窗口尺寸上露出完整画面。
            ctx.schedule_timeout(Duration::from_millis(16), move || {
                if reveal_ctx.motion_gen.with(|slot| *slot) != gen {
                    return;
                }
                reveal_ctx.play_reveal_from_center_motion();
            });
        });
    }

    /// 显示并恢复主窗口：从隐藏/最小化恢复时以与最小化相反的中心展开动画呈现；可见时仅前置。
    pub fn restore_window(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        let hidden_or_iconic = window_ops::window_hidden_or_iconic();
        let busy = self.motion_busy.get_untracked();
        let collapsed = self.collapse_progress.get_untracked() > 0.01;
        if hidden_or_iconic {
            window_ops::show_main_window();
            if collapsed || busy {
                self.play_reveal_from_center_motion();
            }
        } else if busy || collapsed {
            // 收起/隐藏动画途中或已收起但窗口仍可见时再次恢复：从中断进度反向展开，旧完成回调随代次失效。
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
        let owner = ctx.root_owner;
        owner.run(move || {
            request_animation_frame(move |_| drive_progress_frame(next, frame));
        });
    }
}
