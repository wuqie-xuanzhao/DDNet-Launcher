//! UI 动效：nsh 原生弹簧 / 裁剪过渡；启动时左导航轴淡入完成后再从左向右卷轴展开右侧主面板，窗口与页面动效可反复打断。

use super::{Toast, ToastTone, UiCtx};
use crate::ui::{theme, window_ops};
use nsh_core::prelude::*;
use nsh_core::ClipInset;
use std::time::{Duration, Instant};

/// 入场卷轴动画中的单个光点粒子。
#[derive(Clone, Copy)]
pub(crate) struct BootParticle {
    /// 粒子进度（0 起始，1 结束）。
    pub anim: AnimatedValue,
    /// 左侧位置（逻辑点）。
    pub left: f32,
    /// 顶部位置（逻辑点）。
    pub top: f32,
    /// 宽度（逻辑点）。
    pub size: f32,
    /// 高度（逻辑点）；纵向粒子为拉长光条。
    pub height: f32,
    /// 是否使用青色（否则为白色微光）。
    pub cyan: bool,
}

/// 卷轴展开的闭合裁剪：面板从左侧 0 宽度按圆角向内收拢，右侧边缘随动画向右展开。
pub(super) fn closed_clip() -> ClipInset {
    ClipInset::new().right(percentage(1.0)).rounded(px(24.0))
}

/// 卷轴完全展开的裁剪形状（与面板 24pt 圆角一致）。
pub(super) fn open_clip() -> ClipInset {
    ClipInset::new().rounded(px(24.0))
}

/// 创建启动初始状态：左侧导航轴淡入、右侧主面板位移/裁剪与粒子集（减少动态效果时直接为终态）。
pub(super) fn initial_boot() -> (AnimatedValue, AnimatedValue, ClipInset, Vec<BootParticle>) {
    if !theme::motion_enabled() {
        return (
            animated_value(1.0),
            animated_value(0.0),
            open_clip(),
            make_boot_particles(),
        );
    }
    (
        animated_value(0.0),
        animated_value(-theme::BOOT_MAIN_TRAVEL),
        closed_clip(),
        make_boot_particles(),
    )
}

/// 生成固定分布的入场光点，位置与尺寸由确定性伪随机序列决定。
/// 数量控制在小面积重绘范围内，避免粒子层拖累主内容合成帧率。
pub(super) fn make_boot_particles() -> Vec<BootParticle> {
    let mut seed = 0x9e37_79b9u32;
    (0..18)
        .map(|index| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let left = 36.0 + (seed % 1180) as f32;
            let top = 54.0 + ((seed >> 9) % 590) as f32;
            let size = 1.8 + ((seed >> 18) % 28) as f32 / 10.0;
            let height = if index % 4 == 0 { size * 3.4 } else { size };
            BootParticle {
                anim: animated_value(0.0),
                left,
                top,
                size,
                height,
                cyan: index % 3 != 0,
            }
        })
        .collect()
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

    /// 显示提示条。
    pub fn notify(&self, tone: ToastTone, message: impl Into<String>) {
        self.toast.set(Some(Toast {
            message: message.into(),
            tone,
        }));
        self.toast_at.with(|slot| *slot = Some(Instant::now()));
        self.toast_enter.set(0.0);
        if theme::motion_enabled() {
            let _ = self
                .toast_enter
                .spring(1.0, theme::paced(theme::spring_reveal()));
        } else {
            self.toast_enter.set(1.0);
        }
    }

    /// 播放页面/引导步骤入场动画：从下往上弹簧归位，仅使用纯平移以走原生合成缓存。
    pub fn play_page_enter(&self) {
        self.page_slide.set(theme::MOTION_SLIDE);
        if theme::motion_enabled() {
            let _ = self
                .page_slide
                .spring(0.0, theme::paced(theme::spring_spatial()));
        } else {
            self.page_slide.set(0.0);
        }
    }

    /// 播放弹窗入场动画：弹簧淡入。
    pub fn play_modal_enter(&self) {
        self.modal_enter.set(0.0);
        if theme::motion_enabled() {
            let _ = self
                .modal_enter
                .spring(1.0, theme::paced(theme::spring_reveal()));
        } else {
            self.modal_enter.set(1.0);
        }
    }

    /// 不经动画直接落定启动状态：导航轴显示、主面板归位并完全展开、粒子完成。
    pub fn settle_boot_enter(&self) {
        self.boot_side_alpha.set(1.0);
        self.boot_main.set(0.0);
        self.boot_main_clip.set(open_clip());
        for particle in &self.boot_particles {
            particle.anim.set(1.0);
        }
    }

    /// 播放启动入场：左侧导航轴先淡入（220ms ease-out），完成后右侧主面板从左向右卷轴展开，粒子随后错峰淡入并消散。
    pub fn play_boot_enter(&self) {
        if !theme::motion_enabled() {
            self.settle_boot_enter();
            return;
        }
        self.boot_side_alpha.set(0.0);
        self.boot_main.set(-theme::BOOT_MAIN_TRAVEL);
        self.boot_main_clip.set(closed_clip());
        let ctx = self.clone();
        // 等窗口首帧呈现后再开始：先让左侧导航轴淡入，轴就位后主面板才从左向右展开。
        request_animation_frame(move |_| {
            ctx.boot_side_alpha.set(0.0);
            let _ = ctx.boot_side_alpha.timing_with(
                1.0,
                Timing {
                    duration_ms: theme::BOOT_SIDE_FADE_MS,
                    easing: Easing::EaseOut,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            );
            let ctx_main = ctx.clone();
            let schedule = ctx_main.clone();
            schedule.schedule_timeout(
                Duration::from_millis(theme::BOOT_SIDE_FADE_MS as u64),
                move || {
                    ctx_main.boot_main_clip.set(open_clip());
                    let _ = ctx_main
                        .boot_main
                        .spring(0.0, theme::paced(theme::spring_spatial()));
                    for (index, particle) in ctx_main.boot_particles.iter().enumerate() {
                        particle.anim.set(0.0);
                        let _ = particle.anim.timing_with(
                            1.0,
                            Timing {
                                duration_ms: 820.0 + (index % 5) as f32 * 70.0,
                                easing: Easing::EaseOut,
                                delay_ms: 0.0,
                                frame_rate: None,
                            },
                        );
                    }
                },
            );
        });
    }

    /// 安装主窗口生命周期钩子：任务栏恢复播放展开弹簧，窗口重新获得焦点播放轻微落定反馈。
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
        let previous = stored(None::<(bool, bool, bool)>);
        effect(move || {
            let Some(state) = window.state() else {
                return;
            };
            let next = (state.focused, state.minimized, state.visible);
            let last = previous.replace(Some(next));
            // 首次可见时若已获焦点立即播放卷轴；可见但未聚焦则短暂等待焦点，
            // 超时后直接落定终态，避免后台启动时窗口一直是空白。
            let boot_state = ctx.boot_started.with(|flag| {
                if *flag {
                    return 0u32;
                }
                if next.0 && !next.1 && next.2 {
                    *flag = true;
                    return 1;
                }
                if next.2 && !next.1 && !next.0 {
                    return 2;
                }
                0
            });
            match boot_state {
                1 => ctx.play_boot_enter(),
                2 => {
                    let gen = ctx.boot_wait_gen.with(|g| {
                        *g += 1;
                        *g
                    });
                    let ctx_wait = ctx.clone();
                    ctx.schedule_timeout(Duration::from_millis(900), move || {
                        let still_waiting = ctx_wait.boot_wait_gen.with(|g| *g == gen)
                            && !ctx_wait.boot_started.with(|flag| *flag);
                        if still_waiting {
                            ctx_wait.boot_started.with(|flag| *flag = true);
                            ctx_wait.settle_boot_enter();
                        }
                    });
                }
                _ => {
                    if next.1 || !next.2 {
                        ctx.boot_wait_gen.with(|g| *g += 1);
                    }
                }
            }
            let Some(last) = last else {
                return;
            };
            if last.1 && !next.1 && next.2 {
                ctx.play_restore_from_taskbar_motion();
            } else if !last.0 && next.0 && !next.1 && next.2 && !ctx.motion_busy.get_untracked() {
                ctx.play_activate_motion();
            }
        });
    }

    /// 从最小化恢复（点击任务栏/托盘）时播放落定弹簧：内容自下而上滑回原位，纯平移命中合成缓存。
    /// 可反复打断：每次状态恢复都重新给出 24pt 位移再弹簧归零，不设 busy 门禁。
    pub fn play_restore_from_taskbar_motion(&self) {
        if !theme::motion_enabled() || self.exiting.get_untracked() {
            return;
        }
        let gen = self.begin_motion();
        self.motion_dx.set(0.0);
        self.motion_dy.set(RESTORE_TRAVEL);
        let ctx = self.clone();
        request_animation_frame(move |_| {
            let spring = theme::paced(theme::spring_reveal());
            let _ = ctx.motion_dx.spring(0.0, spring);
            let _ = ctx.motion_dy.spring(0.0, spring);
            let ctx_done = ctx.clone();
            let schedule = ctx_done.clone();
            let settle = spring.settle_ms().max(0.0) as u64 + 40;
            schedule.schedule_timeout(Duration::from_millis(settle), move || {
                if ctx_done.motion_gen.with(|slot| *slot) != gen {
                    return;
                }
                ctx_done.motion_busy.set(false);
            });
        });
    }

    /// 已可见窗口被再次唤起（点击任务栏或托盘图标）时，向上落定 8pt 作为反馈；纯平移走合成缓存。
    /// 可反复打断：每次都从 8pt 重新弹簧归零。
    pub fn play_activate_motion(&self) {
        if !theme::motion_enabled() || self.exiting.get_untracked() {
            return;
        }
        self.motion_dy.set(ACTIVATE_TRAVEL);
        let _ = self
            .motion_dy
            .spring(0.0, theme::paced(theme::spring_reveal()));
    }

    /// 播退出动画后退出应用。
    pub fn quit_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        self.exiting.set(true);
        self.exit_progress.set(0.0);
        if !theme::motion_enabled() {
            window_ops::quit_app();
            return;
        }
        let _ = self.exit_progress.timing_with(
            1.0,
            Timing {
                duration_ms: theme::MOTION_EXIT,
                easing: Easing::EaseIn,
                delay_ms: 0.0,
                frame_rate: None,
            },
        );
        self.schedule_timeout(
            Duration::from_millis(theme::MOTION_EXIT as u64 + 16),
            window_ops::quit_app,
        );
    }

    /// 开启新动画代次，使旧的完成回调失效并返回新代次。
    fn begin_motion(&self) -> u64 {
        let gen = self.motion_gen.with(|slot| {
            *slot = slot.wrapping_add(1);
            *slot
        });
        self.motion_busy.set(true);
        gen
    }

    /// 窗口整体滑向 `(dx, dy)`；`hide_after` 为真时弹簧落定后隐藏到托盘。
    /// 连续调用只会重定向同一弹簧，不跳过动画。
    fn slide_window_motion(&self, dx: f32, dy: f32, hide_after: bool) {
        if !theme::motion_enabled() {
            self.motion_dx.set(dx);
            self.motion_dy.set(dy);
            if hide_after {
                window_ops::hide_main_window();
            }
            self.motion_busy.set(false);
            return;
        }
        let gen = self.begin_motion();
        let spring = theme::paced(Spring::new(240.0).damping_ratio(1.0));
        let _ = self.motion_dx.spring(dx, spring);
        let _ = self.motion_dy.spring(dy, spring);
        let ctx = self.clone();
        let wait = spring.settle_ms().max(0.0).ceil() as u64 + 24;
        self.schedule_timeout(Duration::from_millis(wait), move || {
            if ctx.motion_gen.with(|slot| *slot) != gen {
                return;
            }
            if hide_after {
                window_ops::hide_main_window();
            }
            ctx.motion_busy.set(false);
        });
    }

    /// 播放“滑向托盘图标”动画后隐藏到系统托盘；纯平移保持满刷新率，可被新动画打断。
    pub fn hide_to_tray_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        let (dx, dy) = window_ops::motion_target_offset().unwrap_or((0.0, TRAY_FALLBACK_TRAVEL));
        self.slide_window_motion(dx, dy, true);
    }

    /// 从托盘图标展开主窗口；任务栏最小化恢复由窗口状态钩子播放落定弹簧。
    pub fn restore_window_with_animation(&self) {
        if self.exiting.get_untracked() {
            return;
        }
        if window_ops::main_window_iconic() {
            window_ops::show_main_window();
            return;
        }
        if !window_ops::window_hidden_or_iconic() {
            window_ops::show_main_window();
            if self.motion_busy.get_untracked() {
                // 上一个收起/展开动画还在进行：反向重定向，取消其隐藏定时。
                self.slide_window_motion(0.0, 0.0, false);
            } else {
                self.play_activate_motion();
            }
            return;
        }
        // 隐藏到托盘时内容停在托盘方向的位移上；显示后从该位移直接滑回，避免先闪一帧全尺寸。
        self.slide_window_motion(0.0, 0.0, false);
        window_ops::show_main_window();
    }
}

/// 从任务栏最小化恢复时的纵向落定距离（逻辑点）。
const RESTORE_TRAVEL: f32 = 24.0;
/// 已可见窗口被唤起时的纵向落定距离（逻辑点）。
const ACTIVATE_TRAVEL: f32 = 8.0;
/// 无法查询托盘图标坐标时，关闭到托盘的下滑距离（逻辑点）。
const TRAY_FALLBACK_TRAVEL: f32 = 120.0;
