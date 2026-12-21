//! 全局弹窗与提示条：添加目录、移除确认、回滚确认、关闭确认与 Toast。

use super::backend_bridge::BackendRequest;
use super::state::{Toast, ToastTone, UiCtx};
use super::theme::*;
use nsh_core::prelude::*;

/// 挂在应用根节点最上层。
pub(crate) fn overlay_layer(ctx: &UiCtx) -> View {
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .z_index(140)
        .pointer_events(PointerEvents::BoxNone)
        .child(toast_layer(ctx))
        .child(modal_layer(ctx))
}

fn toast_layer(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        match ctx.toast.get() {
            Some(toast) => {
                let ctx_close = ctx.clone();
                vec![view()
                    .absolute()
                    .top(px(64.0))
                    .right(px(20.0))
                    .child(toast_box(toast, move || {
                        ctx_close.toast.set(None);
                    }))
                    .into_element()]
            }
            None => vec![],
        }
    })
}

fn toast_box(toast: Toast, on_close: impl Fn() + 'static) -> View {
    let (accent, background, border) = match toast.tone {
        ToastTone::Info => (CYAN, rgb(0x0d1820), CYAN_LINE),
        ToastTone::Success => (GREEN, rgb(0x0c1a15), rgba(0x58e6aa55)),
        ToastTone::Error => (RED, rgb(0x1b0f12), rgba(0xff6b7a66)),
    };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .max_w(px(420.0))
        .p(px(12.0))
        .px(px(14.0))
        .rounded_xl()
        .bg(background)
        .border_1()
        .border_color(border)
        .on_press(on_close)
        .hover(|s| s.bg(PANEL_HOVER))
        .child(view().w(px(4.0)).h(px(26.0)).rounded_full().bg(accent))
        .child(t_body(toast.message, 12.0).text_color(TEXT).flex_1())
        .child(
            text("关闭")
                .font_family(FONT_BODY)
                .text_size(px(10.5))
                .text_color(MUTED),
        )
}

fn modal_layer(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        if ctx.show_add_dialog.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(add_dialog(&ctx), move || {
                if !ctx_backdrop.validating.get_untracked() {
                    ctx_backdrop.show_add_dialog.set(false);
                }
            })
            .into_element()];
        }
        if let Some(client) = ctx.confirm_remove.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(remove_dialog(&ctx, &client), move || {
                ctx_backdrop.confirm_remove.set(None);
            })
            .into_element()];
        }
        if let Some(record) = ctx.confirm_rollback.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(rollback_dialog(&ctx, &record), move || {
                ctx_backdrop.confirm_rollback.set(None);
            })
            .into_element()];
        }
        if ctx.close_confirm.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(close_dialog(&ctx), move || {
                ctx_backdrop.close_confirm.set(false);
            })
            .into_element()];
        }
        vec![]
    })
}

fn modal_backdrop(content: View, on_backdrop: impl Fn() + 'static) -> View {
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .z_index(150)
        .flex()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .on_press(on_backdrop),
        )
        .child(content)
}

fn add_dialog(ctx: &UiCtx) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_save = ctx.clone();
    let ctx_input = ctx.clone();
    let input = text_input(ctx.add_dialog_path, "例如 D:/Games/DDNet", move |value| {
        ctx_input.add_dialog_path.set(value);
        ctx_input.validate_result.set(None);
        ctx_input.validating.set(false);
    });
    panel()
        .w(px(560.0))
        .bg(rgb(0x0d141c))
        .border_color(CYAN_LINE)
        .p(px(24.0))
        .gap_4()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(32.0))
                .child(t_section("添加客户端")),
        )
        .child(t_title("添加已有客户端", 20.0))
        .child(t_body(
            "填写一个已经存在的 DDNet 客户端目录。启动器只读取目录结构并登记，不会移动或删除文件。",
            12.5,
        ))
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("客户端目录", 12.0).text_color(TEXT))
                .child(input)
                .child(t_dim(
                    "目录中需要包含 DDNet.exe（或 ddnet.exe）、storage.cfg 和 data 目录。",
                    11.0,
                )),
        )
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> { validation_area(&ctx) }
        }))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                let checked = ctx.add_dialog_default.get();
                let ctx_toggle = ctx.clone();
                vec![toggle_row(
                    "设为默认客户端",
                    "添加成功后立即作为启动台的默认启动目标。",
                    checked,
                    move || {
                        let next = !ctx_toggle.add_dialog_default.get_untracked();
                        ctx_toggle.add_dialog_default.set(next);
                    },
                )
                .into_element()]
            }
        }))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_3()
                .w_full()
                .child(btn_secondary(text("取消"), move || {
                    ctx_cancel.show_add_dialog.set(false)
                }))
                .child(btn_secondary(text("校验目录"), {
                    let ctx = ctx.clone();
                    move || ctx.validate_add_dialog()
                }))
                .child(btn_primary(text("添加客户端"), move || {
                    if ctx_save.validating.get_untracked() {
                        return;
                    }
                    match ctx_save.validate_result.get_untracked() {
                        Some(Ok(_)) => ctx_save.save_add_dialog(),
                        _ => ctx_save.validate_add_dialog(),
                    }
                })),
        )
}

fn validation_area(ctx: &UiCtx) -> Vec<AnyElement> {
    if ctx.validating.get() {
        return vec![t_dim("正在校验目录…", 11.5).into_element()];
    }
    match ctx.validate_result.get() {
        None => {
            vec![t_dim("先点击「校验目录」或直接点击「添加客户端」自动校验。", 11.5).into_element()]
        }
        Some(Err(error)) => vec![notice_box(
            format!("校验未通过：{error}"),
            RED,
            RED_TINT,
            rgba(0xff6b7a55),
        )
        .into_element()],
        Some(Ok(client)) => vec![notice_box(
            format!(
                "校验通过：{} {} · {}。{}",
                client.display_name,
                client.version.as_deref().unwrap_or("版本未知"),
                client.install_dir,
                if client.compatibility.can_launch {
                    "结构完整，可以启动。"
                } else {
                    "但兼容性诊断未通过，可能无法启动。"
                }
            ),
            if client.compatibility.can_launch {
                GREEN
            } else {
                YELLOW
            },
            if client.compatibility.can_launch {
                GREEN_TINT
            } else {
                YELLOW_TINT
            },
            rgba(0x58e6aa55),
        )
        .into_element()],
    }
}

fn notice_box(message: String, fg: Rgba, bg: Rgba, border: Rgba) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .rounded_lg()
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(t_body(message, 12.0).text_color(fg))
}

fn remove_dialog(ctx: &UiCtx, client: &crate::models::ClientInstallation) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_confirm = ctx.clone();
    let client_id = client.id.clone();
    panel()
        .w(px(500.0))
        .bg(rgb(0x0d141c))
        .border_color(CYAN_LINE)
        .p(px(24.0))
        .gap_4()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(32.0))
                .child(t_section("移除客户端")),
        )
        .child(t_title("移除客户端记录？", 20.0))
        .child(t_body(
            format!(
                "将把 {}（{}）从启动器列表移除。",
                client.display_name, client.install_dir
            ),
            12.5,
        ))
        .child(notice_box(
            "只移除注册表记录，不会删除磁盘上的客户端文件；如果它原本是默认客户端，默认启动会被清空。"
                .to_string(),
            YELLOW,
            YELLOW_TINT,
            rgba(0xffc26655),
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_3()
                .w_full()
                .child(btn_secondary(text("取消"), move || ctx_cancel.confirm_remove.set(None)))
                .child(btn_danger(text("移除记录"), move || {
                    ctx_confirm.request(BackendRequest::RemoveClient {
                        id: client_id.clone(),
                    });
                    ctx_confirm.confirm_remove.set(None);
                })),
        )
}

fn rollback_dialog(ctx: &UiCtx, record: &crate::models::InstallHistoryRecord) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_confirm = ctx.clone();
    let history_id = record.id.clone();
    panel()
        .w(px(500.0))
        .bg(rgb(0x0d141c))
        .border_color(CYAN_LINE)
        .p(px(24.0))
        .gap_4()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(32.0))
                .child(t_section("回滚安装")),
        )
        .child(t_title("回滚这次安装？", 20.0))
        .child(t_body(
            format!(
                "将把客户端恢复到安装 v{} 之前的文件状态。回滚前请关闭正在运行的客户端。",
                record.version
            ),
            12.5,
        ))
        .child(notice_box(
            record
                .rollback_path
                .clone()
                .map(|path| format!("回滚目录：{path}"))
                .unwrap_or_else(|| "没有可用的回滚目录。".to_string()),
            YELLOW,
            YELLOW_TINT,
            rgba(0xffc26655),
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_3()
                .w_full()
                .child(btn_secondary(text("取消"), move || {
                    ctx_cancel.confirm_rollback.set(None)
                }))
                .child(btn_danger(text("确认回滚"), move || {
                    ctx_confirm.request(BackendRequest::RollbackInstall {
                        history_id: history_id.clone(),
                    });
                    ctx_confirm.confirm_rollback.set(None);
                })),
        )
}

fn close_dialog(ctx: &UiCtx) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_min = ctx.clone();
    let ctx_exit = ctx.clone();
    panel()
        .w(px(500.0))
        .bg(rgb(0x0d141c))
        .border_color(CYAN_LINE)
        .p(px(24.0))
        .gap_4()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(logo_mark(32.0))
                .child(t_section("关闭启动器")),
        )
        .child(t_title("要退出启动器吗？", 20.0))
        .child(t_body(
            "当前关闭行为设为「每次询问」。可以最小化到后台保留运行中的监控，也可以直接退出。",
            12.5,
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_3()
                .w_full()
                .child(btn_quiet(text("取消"), move || {
                    ctx_cancel.close_confirm.set(false)
                }))
                .child(btn_secondary(text("最小化到后台"), move || {
                    ctx_min.close_confirm.set(false);
                    super::window_ops::minimize_main_window();
                }))
                .child(btn_danger(text("退出启动器"), move || {
                    ctx_exit.close_confirm.set(false);
                    super::window_ops::quit_app();
                })),
        )
}
