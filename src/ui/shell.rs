//! 主界面外壳：左侧独立悬浮导航面板 + 画布式内容区，不再用大面板包裹整页。

use super::icons::{icon, Icon};
use super::panel_surface::with_panel_surface;
use super::state::{Page, UiCtx};
use super::theme::*;
use super::{accounts, clients, home, settings, updates};
use nsh_base::button;
use nsh_core::element::Spring;
use nsh_core::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// 外壳四周留白。
pub(crate) const SHELL_PADDING: f32 = 14.0;
/// 左侧导航面板宽度。
pub(crate) const SIDEBAR_WIDTH: f32 = 76.0;
/// 导航面板与内容区间距。
pub(crate) const CONTENT_GAP: f32 = 10.0;
/// 主页面顶部留白（逻辑点）：避开右上角悬浮窗口控制胶囊，避免与页面操作按钮重叠。
pub(crate) const PAGE_TOP_PADDING: f32 = 48.0;

/// 主界面完整外壳。
pub(crate) fn shell_view(ctx: &UiCtx) -> View {
    let (sidebar, content) = shell_parts(ctx, false);
    view()
        .size_full()
        .flex()
        .flex_row()
        .overflow_hidden()
        .p(px(SHELL_PADDING))
        .gap(px(CONTENT_GAP))
        .child(sidebar)
        .child(content)
}

/// 拆分侧边导航面板与页面内容，供主界面与导览复用。
pub(crate) fn shell_parts(ctx: &UiCtx, tour_mode: bool) -> (View, View) {
    let sidebar = sidebar(ctx, tour_mode);
    let content = view()
        .flex()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .child(content(ctx));
    (sidebar, content)
}

/// 侧栏导航项尺寸与间距（逻辑点）。
const NAV_ITEM_SIZE: f32 = 48.0;
/// 侧栏导航项之间的纵向间距。
const NAV_ITEM_GAP: f32 = 4.0;

/// 当前页面在侧栏导航容器中的纵向偏移（逻辑点）。
fn nav_indicator_offset(page: Page, container_height: f32) -> f32 {
    let slot = |index: usize| index as f32 * (NAV_ITEM_SIZE + NAV_ITEM_GAP);
    match page {
        Page::Home => slot(0),
        Page::Clients => slot(1),
        Page::Accounts => slot(2),
        Page::Updates => slot(3),
        Page::Settings => {
            let bottom = container_height - NAV_ITEM_SIZE;
            if bottom > slot(3) {
                bottom
            } else {
                slot(4)
            }
        }
    }
}

fn sidebar(ctx: &UiCtx, tour_mode: bool) -> View {
    let nav_height = signal(0.0f32);
    let ctx_nav = ctx.clone();
    let nav = dynamic(move || -> Vec<AnyElement> {
        let current = ctx_nav.page.get();
        vec![view()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(NAV_ITEM_GAP))
            .w_full()
            .child(nav_item(
                (Icon::Play, "启动台"),
                current == Page::Home,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Home)
                },
            ))
            .child(nav_item(
                (Icon::Grid, "客户端"),
                current == Page::Clients,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Clients)
                },
            ))
            .child(nav_item(
                (Icon::Sparkles, "配置"),
                current == Page::Accounts,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Accounts)
                },
            ))
            .child(nav_item(
                (Icon::Refresh, "更新"),
                current == Page::Updates,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Updates)
                },
            ))
            .into_element()]
    });
    let ctx_settings = ctx.clone();
    let settings_item = dynamic(move || -> Vec<AnyElement> {
        let ctx_click = ctx_settings.clone();
        vec![nav_item(
            (Icon::Settings, "设置"),
            ctx_settings.page.get() == Page::Settings,
            tour_mode,
            move || ctx_click.go_to_page(Page::Settings),
        )
        .into_element()]
    });
    let blob_y = signal(0.0f32);
    let blob_height = signal(NAV_ITEM_SIZE);
    let blob_width = signal(NAV_ITEM_SIZE);
    let last_target = Rc::new(Cell::new(-1.0f32));
    let generation = Rc::new(Cell::new(0u64));
    let ctx_blob = ctx.clone();
    let blob_owner = ctx.root_owner;
    effect(move || {
        let target =
            nav_indicator_offset(ctx_blob.page.get(), nav_height.get()) + NAV_ITEM_SIZE / 2.0;
        if (target - last_target.get()).abs() < 0.1 {
            return;
        }
        let first = last_target.get() < 0.0;
        last_target.set(target);
        let gen = generation.get().wrapping_add(1);
        generation.set(gen);
        if first || reduce_motion() {
            blob_y.set(target);
            blob_height.set(NAV_ITEM_SIZE);
            blob_width.set(NAV_ITEM_SIZE);
            return;
        }
        let motion = NavBlobMotion {
            generation: generation.clone(),
            gen,
            from: blob_y.get_untracked(),
            to: target,
            spring: spring_nav_liquid(),
            started: Instant::now(),
            y: blob_y,
            height: blob_height,
            width: blob_width,
        };
        blob_owner.run(move || {
            request_animation_frame(move |_| drive_nav_blob(motion));
        });
    });
    let blob_center_x = (SIDEBAR_WIDTH - 16.0) / 2.0;
    let nav_blob = view()
        .absolute()
        .top(px(0.0))
        .left(px(blob_center_x - NAV_ITEM_SIZE / 2.0))
        .size(px(NAV_ITEM_SIZE))
        .rounded_full()
        .bg(ACCENT)
        .translate_y(move || px(blob_y.get() - NAV_ITEM_SIZE / 2.0))
        .scale_x(move || blob_width.get() / NAV_ITEM_SIZE)
        .scale_y(move || blob_height.get() / NAV_ITEM_SIZE);
    let indicator_height = nav_height;
    let nav_area = view()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            let height = bounds.size.height.0;
            if (indicator_height.get_untracked() - height).abs() > 0.5 {
                indicator_height.set(height);
            }
        })
        .child(nav_blob)
        .child(nav)
        .child(view().flex_1())
        .child(settings_item);
    with_panel_surface(
        view()
            .flex()
            .flex_col()
            .items_center()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_shrink_0()
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .rounded_3xl()
            .py(px(14.0))
            .px(px(8.0))
            .gap(px(8.0))
            .shadow_lg()
            .window_drag(true),
        ctx,
    )
    .child(logo_mark(38.0))
    .child(view().w(px(26.0)).h(px(1.0)).bg(BORDER).my(px(4.0)))
    .child(nav_area)
}

fn nav_item(
    meta: (Icon, &'static str),
    active: bool,
    tour_mode: bool,
    on_press: impl Fn() + 'static,
) -> View {
    let (kind, label) = meta;
    let icon_color = if active { INK } else { TEXT_SOFT };
    let icon_motion = view()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .scale(1.0)
        .rotate(deg(0.0))
        .translate_y(px(0.0))
        .transition_transform()
        .ease_spring(spring_nav_icon())
        .group_hover(move |s| match kind {
            Icon::Play => s.scale(1.16).rotate(deg(-6.0)).translate_y(px(-1.5)),
            Icon::Grid => s.scale(1.12).rotate(deg(12.0)).translate_y(px(-1.0)),
            Icon::Sparkles => s.scale(1.18).rotate(deg(18.0)).translate_y(px(-1.5)),
            Icon::Refresh => s.scale(1.10).rotate(deg(180.0)),
            Icon::Settings => s.scale(1.12).rotate(deg(-10.0)).translate_y(px(-1.0)),
            _ => s.scale(1.12),
        })
        .child(icon(kind, 20.0, icon_color));
    view()
        .size(px(NAV_ITEM_SIZE))
        .flex_shrink_0()
        .window_drag(false)
        .child(
            button()
                .group()
                .selected(active)
                .accessibility_label(label)
                .on_press(move || {
                    if !tour_mode {
                        on_press();
                    }
                })
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded_full()
                .bg(if !active && tour_mode {
                    PANEL_ALT
                } else {
                    TRANSPARENT
                })
                .border(px(BORDER_WIDTH))
                .border_color(if tour_mode && active {
                    ACCENT
                } else {
                    TRANSPARENT
                })
                .hover(move |s| if active { s } else { s.bg(PANEL_ALT) })
                .active(|s| s.scale(0.94))
                .focus_visible(|s| {
                    s.outline(px(FOCUS_RING_WIDTH))
                        .outline_color(ACCENT)
                        .outline_offset(px(2.0))
                })
                .transition()
                .duration(MOTION_FAST)
                .ease_out()
                .child(icon_motion)
                .tooltip(tooltip_box(label)),
        )
}

/// 侧栏液体背景动画状态：弹簧位置与瞬时速度驱动的拉伸/收窄。
#[derive(Clone)]
struct NavBlobMotion {
    /// 当前动画代次，用于取消被新切页打断的旧帧回调。
    generation: Rc<Cell<u64>>,
    /// 本次动画代次。
    gen: u64,
    /// 动画起点中心 y（逻辑点）。
    from: f32,
    /// 动画终点中心 y（逻辑点）。
    to: f32,
    /// 驱动中心的弹簧参数。
    spring: Spring,
    /// 动画起始时间。
    started: Instant,
    /// 当前液体中心 y。
    y: Signal<f32>,
    /// 当前液体高度：移动越快拉伸越长。
    height: Signal<f32>,
    /// 当前液体宽度：拉伸时按体积近似收窄。
    width: Signal<f32>,
}

/// 侧栏液体背景弹簧：响应快、末端轻微过冲后收住。
fn spring_nav_liquid() -> Spring {
    Spring::new(220.0).damping_ratio(0.82)
}

/// 侧栏图标悬停弹簧：同形图标快速弹跳/旋转，轻度过冲后收住。
fn spring_nav_icon() -> Spring {
    Spring::new(170.0).damping_ratio(0.58)
}

/// 用弹簧位置驱动侧栏液体背景；按瞬时速度拉伸成长胶囊并收窄宽度，静止时恢复圆形。
fn drive_nav_blob(motion: NavBlobMotion) {
    if motion.generation.get() != motion.gen {
        return;
    }
    let elapsed = motion.started.elapsed().as_secs_f32() * 1000.0;
    if elapsed >= motion.spring.settle_ms() || (motion.to - motion.from).abs() < 0.5 {
        motion.y.set(motion.to);
        motion.height.set(NAV_ITEM_SIZE);
        motion.width.set(NAV_ITEM_SIZE);
        return;
    }
    let progress = motion.spring.progress(elapsed);
    let y = motion.from + (motion.to - motion.from) * progress;
    let dt = 10.0f32;
    let before = (elapsed - dt).max(0.0);
    let after = elapsed + dt;
    let span = (after - before).max(0.001);
    let velocity = (motion.to - motion.from)
        * (motion.spring.progress(after) - motion.spring.progress(before))
        / span
        * 1000.0;
    let stretch = (velocity.abs() * 0.012).clamp(0.0, 30.0);
    motion.y.set(y);
    motion.height.set(NAV_ITEM_SIZE + stretch);
    motion.width.set(NAV_ITEM_SIZE - stretch * 0.5);
    let next = motion;
    request_animation_frame(move |_| drive_nav_blob(next));
}

/// 渲染指定主页面内容。
fn page_view(ctx: &UiCtx, page: Page) -> View {
    match page {
        Page::Home => home::home_page(ctx),
        Page::Clients => clients::clients_page(ctx),
        Page::Accounts => accounts::accounts_page(ctx),
        Page::Updates => updates::updates_page(ctx),
        Page::Settings => settings::settings_page(ctx),
    }
}

/// 渲染一个常驻主页面：页面只构建一次，切换时切换可见性并播放淡入上移动画。
fn page_slot(ctx: &UiCtx, page: Page, content: View, entered: Signal<bool>) -> View {
    let ctx_visible = ctx.clone();
    let ctx_opacity = ctx.clone();
    let ctx_offset = ctx.clone();
    let ctx_entered = entered;
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .flex()
        .flex_col()
        .style_when(move || ctx_visible.page.get() != page, |s| s.invisible())
        .opacity(move || {
            if ctx_opacity.page.get() == page && ctx_entered.get() {
                1.0f32
            } else {
                0.0f32
            }
        })
        .translate_y(move || {
            if ctx_offset.page.get() == page && ctx_entered.get() {
                px(0.0)
            } else {
                px(MOTION_PAGE_RISE)
            }
        })
        .transition_opacity()
        .transition_transform()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_PAGE })
        .ease_bezier(0.25, 0.46, 0.45, 0.94)
        .child(content)
}

fn content(ctx: &UiCtx) -> View {
    // 首帧先用进入起点，下一帧再翻转以触发 nsh 原生 transition（首次样式不会从默认值过渡）。
    let page_entered = signal(reduce_motion());
    if !page_entered.get_untracked() {
        let entered = page_entered;
        let owner = ctx.root_owner;
        owner.run(move || {
            request_animation_frame(move |_| entered.set(true));
        });
    }
    let pages = [
        (Page::Home, page_view(ctx, Page::Home)),
        (Page::Clients, page_view(ctx, Page::Clients)),
        (Page::Accounts, page_view(ctx, Page::Accounts)),
        (Page::Updates, page_view(ctx, Page::Updates)),
        (Page::Settings, page_view(ctx, Page::Settings)),
    ];
    let mut body = view()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .relative();
    for (page, page_content) in pages {
        body = body.child(page_slot(ctx, page, page_content, page_entered));
    }
    with_panel_surface(
        view()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_hidden()
            .rounded_3xl(),
        ctx,
    )
    .border(px(BORDER_WIDTH))
    .border_color(BORDER)
    .child(body)
}
