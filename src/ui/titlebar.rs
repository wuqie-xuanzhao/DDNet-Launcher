//! 自定义无边框标题栏：拖拽、最小化、最大化与关闭。

use super::state::UiCtx;
use super::theme::*;
use nsh_core::desktop::WindowControl;
use nsh_core::prelude::*;

/// 标题栏高度。
pub(crate) const TITLE_BAR_HEIGHT: f32 = 52.0;

/// 渲染标题栏。
pub(crate) fn title_bar_view(ctx: &UiCtx) -> View {
    let ctx_close = ctx.clone();
    let ctx_fatal = ctx.clone();
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(TITLE_BAR_HEIGHT))
        .px(px(16.0))
        .bg(rgb(0x080c11))
        .border_b_1()
        .border_b_color(BORDER)
        .window_drag(true)
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(28.0))
                .child(
                    text("DDNET MANAGER")
                        .font_family(FONT_DISPLAY)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(14.0))
                        .text_color(TEXT),
                )
                .child(
                    text(version)
                        .font_family(FONT_MONO)
                        .text_size(px(10.5))
                        .text_color(MUTED),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .child(window_control_button("—", WindowControl::Minimize))
                .child(window_control_button("▢", WindowControl::Maximize))
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(46.0))
                        .h(px(TITLE_BAR_HEIGHT))
                        .window_drag(false)
                        .text_color(TEXT_SOFT)
                        .on_press(move || {
                            if ctx_fatal.phase.get_untracked() == super::state::UiPhase::Fatal {
                                super::window_ops::quit_app();
                            } else {
                                ctx_close.request_close();
                            }
                        })
                        .hover(|s| s.bg(rgba(0xff6b7a48)).text_color(TEXT))
                        .child(text("✕").font_family(FONT_ICON).text_size(px(13.0))),
                ),
        )
}

/// 原生窗口控制按钮。
fn window_control_button(glyph: &'static str, control: WindowControl) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.0))
        .h(px(TITLE_BAR_HEIGHT))
        .window_drag(false)
        .window_control(control)
        .text_color(TEXT_SOFT)
        .hover(|s| s.bg(rgba(0xffffff12)).text_color(TEXT))
        .child(text(glyph).font_family(FONT_ICON).text_size(px(12.0)))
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
