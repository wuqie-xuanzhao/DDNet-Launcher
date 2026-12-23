//! 悬浮窗口控制：右上角拟态玻璃胶囊与关闭确认。

use super::icons::{icon, Icon};
use super::shell::{CONTENT_GAP, SHELL_PADDING, SIDEBAR_WIDTH};
use super::state::UiCtx;
use super::theme::*;
use nsh_core::desktop::WindowControl;
use nsh_core::prelude::*;

/// 顶部可交互区域高度。
pub(crate) const TITLE_BAR_HEIGHT: f32 = 40.0;
/// 右侧面板顶部窗口拖拽热区高度：覆盖面板顶部留白，避开下方 30pt 起始的页面标题与操作控件。
const PANEL_DRAG_HEIGHT: f32 = 28.0;
/// 四边缩放热区厚度：覆盖窗口四周透明留白，并压住可见面板边缘 3pt。
const RESIZE_EDGE_THICKNESS: f32 = SHELL_PADDING + 3.0;
/// 四角缩放热区边长：从窗口外沿覆盖到面板 24pt 圆角弧线的内侧，
/// 与四边热区（17pt）一起完整覆盖面板圆角且不侵入面板内部控件。
const RESIZE_CORNER_SIZE: f32 = 28.0;

/// 右侧面板顶部窗口拖拽热区（挂载在窗口内容根层）。
/// 只覆盖右侧面板上方留白，不拦截页面标题与顶部操作控件；层级低于窗口控制、缩放热区与弹窗层。
pub(crate) fn panel_drag_region() -> View {
    let left = SHELL_PADDING + SIDEBAR_WIDTH + CONTENT_GAP;
    view()
        .absolute()
        .top(px(SHELL_PADDING))
        .left(px(left))
        .right(px(SHELL_PADDING))
        .h(px(PANEL_DRAG_HEIGHT))
        .z_index(110)
        .window_drag(true)
}

/// 渲染悬浮在内容面板右上角的窗口控制组。
pub(crate) fn title_bar_view(ctx: &UiCtx) -> View {
    let ctx_close = ctx.clone();
    let ctx_fatal = ctx.clone();
    let ctx_min = ctx.clone();
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(130)
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .absolute()
                .top(px(11.0))
                .right(px(22.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .p(px(4.0))
                .rounded_2xl()
                .bg(rgba(0x1f2126e8))
                .border_1()
                .border_color(BORDER)
                .shadow_lg()
                .window_drag(false)
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(40.0))
                        .h(px(30.0))
                        .rounded_xl()
                        .window_drag(false)
                        .on_press(move || {
                            let _ = &ctx_min;
                            crate::ui::window_ops::minimize_main_window();
                        })
                        .hover(|s| s.bg(rgba(0xffffff12)))
                        .transition_colors()
                        .duration(MOTION_FAST)
                        .ease_out()
                        .child(icon(Icon::Minimize, 13.0, TEXT_SOFT)),
                )
                .child(window_control_button(
                    Icon::Maximize,
                    WindowControl::Maximize,
                ))
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(40.0))
                        .h(px(30.0))
                        .rounded_xl()
                        .window_drag(false)
                        .on_press(move || {
                            if ctx_fatal.phase.get_untracked() == super::state::UiPhase::Fatal {
                                ctx_fatal.quit_with_animation();
                            } else {
                                ctx_close.request_close();
                            }
                        })
                        .hover(|s| s.bg(rgba(0xff6b7a45)))
                        .transition_colors()
                        .duration(MOTION_FAST)
                        .ease_out()
                        .child(icon(Icon::Close, 13.0, TEXT_SOFT)),
                ),
        )
}

/// 原生窗口控制按钮。
fn window_control_button(kind: Icon, control: WindowControl) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .w(px(40.0))
        .h(px(30.0))
        .rounded_xl()
        .window_drag(false)
        .window_control(control)
        .hover(|s| s.bg(rgba(0xffffff12)))
        .transition_colors()
        .duration(MOTION_FAST)
        .ease_out()
        .child(icon(kind, 13.0, TEXT_SOFT))
}

/// 无边框窗口四边/四角的缩放热区（直接作为根节点子元素挂载）。
/// 窗口四周存在透明留白，热区需对齐实际绘制出来的面板边缘而非窗口外沿。
pub(crate) fn resize_edges() -> Vec<View> {
    use nsh_core::desktop::ResizeEdge;
    vec![
        resize_handle(ResizeEdge::Top),
        resize_handle(ResizeEdge::Bottom),
        resize_handle(ResizeEdge::Left),
        resize_handle(ResizeEdge::Right),
        resize_corner(ResizeEdge::TopLeft),
        resize_corner(ResizeEdge::TopRight),
        resize_corner(ResizeEdge::BottomLeft),
        resize_corner(ResizeEdge::BottomRight),
    ]
}

fn resize_handle(edge: nsh_core::desktop::ResizeEdge) -> View {
    use nsh_core::desktop::ResizeEdge;
    let base = view().absolute().window_resize(edge).z_index(120);
    match edge {
        ResizeEdge::Top => base
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(RESIZE_EDGE_THICKNESS)),
        ResizeEdge::Bottom => base
            .bottom(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(RESIZE_EDGE_THICKNESS)),
        ResizeEdge::Left => base
            .left(px(0.0))
            .top(px(0.0))
            .bottom(px(0.0))
            .w(px(RESIZE_EDGE_THICKNESS)),
        ResizeEdge::Right => base
            .right(px(0.0))
            .top(px(0.0))
            .bottom(px(0.0))
            .w(px(RESIZE_EDGE_THICKNESS)),
        _ => base,
    }
}

fn resize_corner(edge: nsh_core::desktop::ResizeEdge) -> View {
    use nsh_core::desktop::ResizeEdge;
    let base = view()
        .absolute()
        .z_index(120)
        .w(px(RESIZE_CORNER_SIZE))
        .h(px(RESIZE_CORNER_SIZE))
        .window_resize(edge);
    match edge {
        ResizeEdge::TopLeft => base.top(px(0.0)).left(px(0.0)),
        ResizeEdge::TopRight => base.top(px(0.0)).right(px(0.0)),
        ResizeEdge::BottomLeft => base.bottom(px(0.0)).left(px(0.0)),
        ResizeEdge::BottomRight => base.bottom(px(0.0)).right(px(0.0)),
        _ => base,
    }
}
