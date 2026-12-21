//! 致命错误页。

use super::theme::*;
use nsh_core::prelude::*;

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
                .bg(POPUP)
                .w(px(520.0))
                .p(px(32.0))
                .gap_4()
                .items_center()
                .shadow_2xl()
                .child(logo_mark(56.0))
                .child(t_title("启动器初始化失败", 24.0))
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
