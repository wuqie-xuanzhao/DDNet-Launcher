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
        match ctx.app_update.get() {
            None => vec![],
            Some(Err(error)) => vec![view()
                .w_full()
                .p(px(14.0))
                .rounded_xl()
                .bg(RED_TINT)
                .border(px(BORDER_WIDTH))
                .border_color(RED_LINE)
                .child(t_body(format!("检查启动器更新失败：{error}"), 12.0).text_color(RED))
                .into_element()],
            Some(Ok(update)) => {
                let mut items: Vec<AnyElement> = Vec::new();
                items.push(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            t_body(
                                format!(
                                    "当前 {} · 最新 {}",
                                    update.current_version, update.latest_version
                                ),
                                12.5,
                            )
                            .text_color(TEXT),
                        )
                        .child(if update.has_update {
                            badge("有新版本", ACCENT, ACCENT_TINT).into_element()
                        } else {
                            badge("已是最新", GREEN, GREEN_TINT).into_element()
                        })
                        .into_element(),
                );
                if let Some(notes) = update.release_notes.clone() {
                    if !notes.trim().is_empty() {
                        items.push(t_dim(notes, 11.0).number_of_lines(4u32).into_element());
                    }
                }
                if update.has_update {
                    let url = update.release_url.clone();
                    items.push(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(btn_primary(text("打开发布页"), move || {
                                drop(open_url(url.clone()));
                            }))
                            .child(t_dim(
                                "当前仅提示新版本，不会自动替换正在运行的启动器。",
                                11.0,
                            ))
                            .into_element(),
                    );
                }
                vec![panel()
                    .w_full()
                    .bg(TINT_07)
                    .p(px(16.0))
                    .gap_3()
                    .children(items)
                    .into_element()]
            }
        }
    })
    .into_element()
}
