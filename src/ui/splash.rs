//! 启动加载画面与致命错误页。

use super::theme::*;
use nsh_core::prelude::*;

/// 启动加载画面。
pub(crate) fn splash_view(progress: Signal<f32>, stage: Signal<String>) -> View {
    view()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(BG)
        .overflow_hidden()
        .child(
            view()
                .absolute()
                .top(px(-120.0))
                .left(px(-80.0))
                .size(px(360.0))
                .rounded_full()
                .bg(rgba(0x41f2ff08)),
        )
        .child(
            view()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .child(logo_mark(76.0))
                .child(
                    text("DDNET MANAGER")
                        .font_family(FONT_DISPLAY)
                        .font_weight(FontWeight::BLACK)
                        .text_size(px(30.0))
                        .text_color(TEXT),
                )
                .child(
                    text("为 DDNet 玩家准备的客户端启动器")
                        .font_family(FONT_BODY)
                        .text_size(px(13.0))
                        .text_color(MUTED),
                ),
        )
        .child(
            view()
                .absolute()
                .left(px(48.0))
                .right(px(48.0))
                .bottom(px(34.0))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_end()
                        .justify_between()
                        .w_full()
                        .child(
                            text(move || stage.get())
                                .font_family(FONT_BODY)
                                .text_size(px(12.0))
                                .text_color(TEXT_SOFT),
                        )
                        .child(
                            text(move || format!("{:.0}%", progress.get().clamp(0.0, 1.0) * 100.0))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(22.0))
                                .text_color(CYAN),
                        ),
                )
                .child(progress_bar(move || progress.get(), CYAN, 5.0)),
        )
}

/// 致命错误页。
pub(crate) fn fatal_view(message: String) -> View {
    view()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(BG)
        .child(
            panel()
                .w(px(520.0))
                .p(px(28.0))
                .gap_4()
                .items_center()
                .child(logo_mark(52.0))
                .child(t_title("启动器初始化失败", 22.0))
                .child(t_body(message, 13.0).text_center())
                .child(
                    t_dim(
                        "通常是数据目录不可写或数据库文件损坏。可以关闭其他占用中的启动器后重试。",
                        12.0,
                    )
                    .text_center(),
                )
                .child(btn_primary(text("退出启动器"), || {
                    super::window_ops::quit_app()
                })),
        )
}
