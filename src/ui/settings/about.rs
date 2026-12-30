//! 设置页「关于」分区：版本、数据目录与启动器自更新检查。

use super::{setting_stack_row, settings_group};
use crate::paths;
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「关于」分区。
pub(super) fn about_section(ctx: &UiCtx) -> View {
    let ctx_check = ctx.clone();
    let checking = ctx.app_update_checking.get();
    let info = view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(36.0))
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            t_body(
                                format!("DDNet Launcher v{}", env!("CARGO_PKG_VERSION")),
                                13.0,
                            )
                            .text_color(TEXT),
                        )
                        .child(t_mono(
                            format!(
                                "数据目录 {} · 缓存目录 {}",
                                paths::data_root().to_string_lossy().replace('\\', "/"),
                                paths::cache_root().to_string_lossy().replace('\\', "/")
                            ),
                            10.5,
                        ))
                        .child(t_dim(
                            "界面字体使用 MiSans（© 北京小米移动软件有限公司 / 汉仪字库）；许可证见 assets/fonts/MiSans-LICENSE.txt。",
                            10.5,
                        )),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(if checking {
                    btn_secondary_disabled(text("正在检查…"))
                } else {
                    btn_secondary(text("检查启动器更新"), move || {
                        if ctx_check.app_update_checking.get_untracked() {
                            return;
                        }
                        ctx_check.app_update_checking.set(true);
                        ctx_check.request(BackendRequest::CheckAppUpdate);
                    })
                }),
        );
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(settings_group(
            "关于 DDNet Launcher",
            vec![setting_stack_row(
                "版本与许可",
                "纯 Rust 桌面启动器；本地管理客户端、更新下载与回滚。",
                info,
            )],
        ))
        .child(app_update_result(ctx))
}

/// 启动器自更新检查结果（错误或更新详情卡片）。
fn app_update_result(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let busy = ctx.app_update_checking.get();
        match ctx.app_update.get() {
            None => vec![],
            Some(Err(error)) => vec![app_update_error(&error)],
            Some(Ok(update)) => vec![app_update_card(&ctx, &update, busy)],
        }
    })
    .into_element()
}
