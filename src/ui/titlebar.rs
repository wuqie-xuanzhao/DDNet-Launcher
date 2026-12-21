//! 悬浮窗口控制：右上角拟态玻璃胶囊与关闭确认。

use super::icons::{icon, Icon};
use super::state::UiCtx;
use super::theme::*;
use nsh_core::desktop::WindowControl;
use nsh_core::prelude::*;

/// 顶部可交互区域高度。
pub(crate) const TITLE_BAR_HEIGHT: f32 = 40.0;

/// 渲染悬浮在内容面板右上角的窗口控制组。
pub(crate) fn title_bar_view(ctx: &UiCtx) -> View {
    let ctx_close = ctx.clone();
    let ctx_fatal = ctx.clone();
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .z_index(100)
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
                .child(window_control_button(
                    Icon::Minimize,
                    WindowControl::Minimize,
                ))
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
                                super::window_ops::quit_app();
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
        ResizeEdge::Top => base.top(px(0.0)).left(px(0.0)).right(px(0.0)).h(px(4.0)),
        ResizeEdge::Bottom => base.bottom(px(0.0)).left(px(0.0)).right(px(0.0)).h(px(4.0)),
        ResizeEdge::Left => base.left(px(0.0)).top(px(0.0)).bottom(px(0.0)).w(px(4.0)),
        ResizeEdge::Right => base.right(px(0.0)).top(px(0.0)).bottom(px(0.0)).w(px(4.0)),
        _ => base,
    }
}

fn resize_corner(edge: nsh_core::desktop::ResizeEdge) -> View {
    use nsh_core::desktop::ResizeEdge;
    let base = view()
        .absolute()
        .z_index(120)
        .w(px(8.0))
        .h(px(8.0))
        .window_resize(edge);
    match edge {
        ResizeEdge::TopLeft => base.top(px(0.0)).left(px(0.0)),
        ResizeEdge::TopRight => base.top(px(0.0)).right(px(0.0)),
        ResizeEdge::BottomLeft => base.bottom(px(0.0)).left(px(0.0)),
        ResizeEdge::BottomRight => base.bottom(px(0.0)).right(px(0.0)),
        _ => base,
    }
}
