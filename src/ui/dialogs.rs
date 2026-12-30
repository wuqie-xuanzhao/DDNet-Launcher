//! 全局弹窗与提示条：添加客户端、移除确认、回滚确认、关闭确认与 Toast。

mod config_confirm;
mod instance_picker;
mod launch_options;
mod storage;
use launch_options::launch_options_dialog;

use super::backend_bridge::BackendRequest;
use super::icons::{icon, Icon};
use super::shell::{CONTENT_GAP, SHELL_PADDING, SIDEBAR_WIDTH};
use super::state::{Toast, UiCtx, UiPhase};
use super::theme::*;
use super::titlebar;
use nsh_base::{button, dialog};
use nsh_core::prelude::*;
use std::rc::Rc;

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
                    .bottom(px(22.0))
                    .right(px(22.0))
                    .z_index(141)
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
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .max_w(px(420.0))
        .py(px(8.0))
        .pl(px(14.0))
        .pr(px(8.0))
        .rounded_2xl()
        .bg(POPUP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .shadow_lg()
        .child(t_body(toast.message, 12.5).text_color(TEXT).flex_1())
        .child(
            button()
                .accessibility_label("关闭提示")
                .on_press(on_close)
                .flex()
                .items_center()
                .justify_center()
                .w(px(28.0))
                .h(px(28.0))
                .rounded_lg()
                .hover(|s| s.bg(TINT_12))
                .focus_visible(|s| {
                    s.outline(px(FOCUS_RING_WIDTH))
                        .outline_color(ACCENT)
                        .outline_offset(px(2.0))
                })
                .transition_colors()
                .duration(MOTION_FAST)
                .ease_out()
                .child(icon(Icon::Close, 13.0, TEXT_SOFT)),
        )
}

fn modal_layer(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        if ctx.show_instance_picker.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "选择主页实例",
                instance_picker::instance_picker_dialog(&ctx),
                move || ctx_backdrop.close_instance_picker(),
            )
            .into_element()];
        }
        if ctx.show_add_dialog.get() {
            let ctx_backdrop = ctx.clone();
            return vec![
                modal_backdrop(&ctx, "添加客户端", add_dialog(&ctx), move || {
                    if ctx_backdrop.validating.get_untracked()
                        || ctx_backdrop.picking_directory.get_untracked()
                        || ctx_backdrop.upsert_pending.get_untracked().is_some()
                    {
                        return;
                    }
                    ctx_backdrop.show_add_dialog.set(false);
                })
                .into_element(),
            ];
        }
        if let Some(client) = ctx.rename_target.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "重命名客户端",
                rename_dialog(&ctx, &client),
                move || {
                    ctx_backdrop.rename_target.set(None);
                },
            )
            .into_element()];
        }
        if let Some(confirm) = ctx.config_confirm.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "确认配置操作",
                config_confirm::config_confirm_dialog(&ctx, &confirm),
                move || {
                    ctx_backdrop.config_confirm.set(None);
                },
            )
            .into_element()];
        }
        if let Some(client) = ctx.launch_options_target.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "高级启动设置",
                launch_options_dialog(&ctx, &client),
                move || {
                    if !ctx_backdrop.launch_options_saving.get_untracked() {
                        ctx_backdrop.launch_options_target.set(None);
                    }
                },
            )
            .into_element()];
        }
        if let Some(client) = ctx.launch_profile_target.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "选择启动配置",
                launch_profile_dialog(&ctx, &client),
                move || {
                    ctx_backdrop.launch_profile_target.set(None);
                },
            )
            .into_element()];
        }
        if let Some(client) = ctx.confirm_remove.get() {
            // 危险确认弹窗不响应遮罩点击，避免误触关闭。
            return vec![
                modal_backdrop(&ctx, "移除客户端", remove_dialog(&ctx, &client), || {})
                    .into_element(),
            ];
        }
        if let Some(record) = ctx.confirm_rollback.get() {
            return vec![
                modal_backdrop(&ctx, "回滚安装", rollback_dialog(&ctx, &record), || {})
                    .into_element(),
            ];
        }
        if let Some(entry) = ctx.confirm_restore_backup.get() {
            return vec![modal_backdrop(
                &ctx,
                "恢复备份",
                storage::restore_backup_dialog(&ctx, &entry),
                || {},
            )
            .into_element()];
        }
        if let Some(entry) = ctx.confirm_delete_backup.get() {
            return vec![modal_backdrop(
                &ctx,
                "删除备份",
                storage::delete_backup_dialog(&ctx, &entry),
                || {},
            )
            .into_element()];
        }
        if ctx.close_confirm.get() {
            let ctx_backdrop = ctx.clone();
            return vec![modal_backdrop(
                &ctx,
                "退出 DDNet Launcher",
                close_dialog(&ctx),
                move || {
                    ctx_backdrop.close_confirm.set(false);
                },
            )
            .into_element()];
        }
        vec![]
    })
}

/// 主界面遮罩：按左右独立面板圆角裁剪，并补上右上角窗口控制胶囊形状。
fn modal_main_backdrop(callback: &Rc<dyn Fn()>) -> View {
    let left_cb = callback.clone();
    let right_cb = callback.clone();
    let title_cb = callback.clone();
    let mask_bleed = 2.0;
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .p(px(SHELL_PADDING))
                .flex()
                .flex_row()
                .gap(px(CONTENT_GAP))
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    view()
                        .w(px(SIDEBAR_WIDTH))
                        .h_full()
                        .rounded_3xl()
                        .bg(OVERLAY)
                        .on_press(move || left_cb()),
                )
                .child(
                    view()
                        .flex_1()
                        .h_full()
                        .rounded_3xl()
                        .bg(OVERLAY)
                        .on_press(move || right_cb()),
                ),
        )
        .child(
            // 只拦截指针；窗口控制胶囊在弹窗打开时自行隐藏，避免再叠一层 OVERLAY 变成纯黑块。
            view()
                .absolute()
                .top(px(titlebar::TITLE_CONTROLS_TOP - mask_bleed))
                .right(px(titlebar::TITLE_CONTROLS_RIGHT - mask_bleed))
                .w(px(titlebar::TITLE_CONTROLS_WIDTH + mask_bleed * 2.0))
                .h(px(titlebar::TITLE_CONTROLS_HEIGHT + mask_bleed * 2.0))
                .rounded_2xl()
                .on_press(move || title_cb()),
        )
}

/// 全窗遮罩：引导等非主界面阶段直接铺满窗口。
fn modal_full_backdrop(callback: &Rc<dyn Fn()>) -> View {
    let cb = callback.clone();
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .bg(OVERLAY)
        .on_press(move || cb())
}

fn modal_backdrop(
    ctx: &UiCtx,
    label: &'static str,
    content: View,
    on_backdrop: impl Fn() + 'static,
) -> impl IntoElement {
    let callback: Rc<dyn Fn()> = Rc::new(on_backdrop);
    let backdrop = if ctx.phase.get() == UiPhase::Main {
        modal_main_backdrop(&callback)
    } else {
        modal_full_backdrop(&callback)
    };
    let cancel_cb = callback.clone();
    dialog()
        .label(label)
        // 使用原地淡入/淡出替代 nsh 默认 Slide：保留退出动画，同时不让遮罩整体向下滑动。
        .animation(ModalAnimation::Fade)
        .close_on_escape(false)
        .on_cancel(move || cancel_cb())
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .z_index(150)
        .flex()
        .items_center()
        .justify_center()
        .child(backdrop)
        .child(
            view()
                .relative()
                .z_index(1)
                .window_drag(false)
                .child(content),
        )
}

fn dialog_panel(width: f32) -> View {
    panel()
        .window_drag(false)
        .w(px(width))
        .bg(POPUP)
        .border_color(BORDER_STRONG)
        .rounded_3xl()
        .p(px(26.0))
        .gap(px(16.0))
        .shadow_2xl()
}

fn dialog_header(label: &'static str) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(logo_mark(34.0))
        .child(t_section(label))
}

fn add_dialog(ctx: &UiCtx) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_input = ctx.clone();
    let input = text_input(
        ctx.add_dialog_path,
        "可粘贴路径，或点击右侧选择文件夹",
        move |value| {
            ctx_input.add_dialog_path.set(value);
            ctx_input.validate_result.set(None);
            ctx_input.validating.set(false);
        },
    );
    let ctx_name = ctx.clone();
    let name_input = text_input(
        ctx.add_dialog_name,
        "可选：留空则使用自动识别名称",
        move |value| ctx_name.add_dialog_name.set(value),
    );
    let dir_input = input;
    dialog_panel(560.0)
        .child(dialog_header("添加客户端"))
        .child(t_title("添加已有客户端", 21.0))
        .child(t_body(
            "填写一个已经存在的 DDNet / Teeworlds 等客户端目录。启动器只识别客户端类型与版本并登记为外部实例，不会移动或删除文件。",
            13.0,
        ))
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("客户端目录", 12.5).text_color(TEXT))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(view().flex_1().child(dir_input))
                        .child(dynamic({
                            let ctx = ctx.clone();
                            move || -> Vec<AnyElement> {
                                let ctx_pick = ctx.clone();
                                vec![if ctx.picking_directory.get() {
                                    btn_secondary_disabled(text("选择中…")).into_element()
                                } else if ctx.validating.get() || ctx.upsert_pending.get().is_some()
                                {
                                    btn_secondary_disabled(text("选择文件夹…")).into_element()
                                } else {
                                    btn_secondary(text("选择文件夹…"), move || {
                                        ctx_pick.pick_add_dialog_directory();
                                    })
                                    .into_element()
                                }]
                            }
                        })),
                )
                .child(t_dim(
                    "目录需要包含 client 可执行文件、storage.cfg 和 data 目录；例如 DDNet.exe 或 teeworlds.exe。",
                    11.0,
                )),
        )
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("显示名称", 12.5).text_color(TEXT))
                .child(name_input)
                .child(t_dim(
                    "不在内置名单中的客户端会归为自定义客户端；填写名称后可在此重命名并记住。",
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
                .gap(px(10.0))
                .w_full()
                .child(btn_secondary(text("取消"), move || {
                    if ctx_cancel.upsert_pending.get_untracked().is_none()
                        && !ctx_cancel.picking_directory.get_untracked()
                    {
                        ctx_cancel.show_add_dialog.set(false);
                    }
                }))
                .child(dynamic({
                    let ctx = ctx.clone();
                    move || -> Vec<AnyElement> {
                        if ctx.picking_directory.get() {
                            return vec![btn_secondary_disabled(text("校验目录")).into_element()];
                        }
                        if ctx.validate_result.get().is_some() {
                            let ctx_validate = ctx.clone();
                            vec![btn_secondary(text("重新校验"), move || {
                                ctx_validate.validate_add_dialog()
                            })
                            .into_element()]
                        } else {
                            let ctx_validate = ctx.clone();
                            vec![btn_secondary(text("校验目录"), move || {
                                ctx_validate.validate_add_dialog()
                            })
                            .into_element()]
                        }
                    }
                }))
                .child(dynamic({
                    let ctx = ctx.clone();
                    move || -> Vec<AnyElement> {
                        if ctx.picking_directory.get() {
                            return vec![btn_primary_disabled(text("选择中…")).into_element()];
                        }
                        if ctx.upsert_pending.get().is_some() {
                            return vec![btn_primary_disabled(text("正在保存…")).into_element()];
                        }
                        if ctx.validating.get() {
                            return vec![btn_secondary_disabled(text("校验中…")).into_element()];
                        }
                        let ready_to_save = matches!(
                            ctx.validate_result.get(),
                            Some(Ok(client))
                                if client.health == crate::models::ClientHealth::Ok
                                    && client.compatibility.can_launch
                        );
                        let ctx_save = ctx.clone();
                        vec![if ready_to_save {
                            btn_primary(text("添加客户端"), move || ctx_save.save_add_dialog())
                                .into_element()
                        } else {
                            btn_primary(text("校验目录"), move || {
                                ctx_save.validate_add_dialog()
                            })
                            .into_element()
                        }]
                    }
                })),
        )
}

fn validation_area(ctx: &UiCtx) -> Vec<AnyElement> {
    if ctx.upsert_pending.get().is_some() {
        return vec![t_dim("正在保存客户端记录…", 11.5).into_element()];
    }
    if ctx.validating.get() {
        return vec![t_dim("正在校验目录…", 11.5).into_element()];
    }
    match ctx.validate_result.get() {
        None => {
            vec![t_dim("先点击「校验目录」或直接点击「添加客户端」自动校验。", 11.5).into_element()]
        }
        Some(Err(error)) => {
            vec![notice_box(format!("校验未通过：{error}"), RED, RED_TINT, RED_LINE).into_element()]
        }
        Some(Ok(client)) => {
            let healthy = client.health == crate::models::ClientHealth::Ok;
            let launchable = healthy && client.compatibility.can_launch;
            let detail = if !healthy {
                "目录结构不完整，不能保存为客户端。"
            } else if !launchable {
                "兼容性诊断未通过，可能无法启动。"
            } else {
                "结构完整，可以启动。"
            };
            let fg = if !healthy {
                RED
            } else if !launchable {
                YELLOW
            } else {
                GREEN
            };
            let bg = if !healthy {
                RED_TINT
            } else if !launchable {
                YELLOW_TINT
            } else {
                GREEN_TINT
            };
            let border = if !healthy {
                RED_LINE
            } else if !launchable {
                YELLOW_LINE
            } else {
                GREEN_LINE
            };
            vec![notice_box(
                format!(
                    "校验结果：{} {} · {}。{}",
                    client.display_name,
                    client.version.as_deref().unwrap_or("版本未知"),
                    client.install_dir,
                    detail
                ),
                fg,
                bg,
                border,
            )
            .into_element()]
        }
    }
}

fn notice_box(
    message: String,
    fg: AdaptiveColor,
    bg: AdaptiveColor,
    border: AdaptiveColor,
) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(bg)
        .border(px(BORDER_WIDTH))
        .border_color(border)
        .child(t_body(message, 12.0).text_color(fg))
}

fn rename_dialog(ctx: &UiCtx, client: &crate::models::ClientInstallation) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_save = ctx.clone();
    let ctx_input = ctx.clone();
    let input = text_input(ctx.rename_name, "输入新的显示名称", move |value| {
        ctx_input.rename_name.set(value);
    });
    dialog_panel(520.0)
        .child(dialog_header("重命名客户端"))
        .child(t_title("修改显示名称", 21.0))
        .child(t_body(
            format!(
                "为 {}（{}）设置展示名称。只修改启动器内记录，不改动磁盘文件。",
                client.display_name, client.install_dir
            ),
            13.0,
        ))
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("显示名称", 12.5).text_color(TEXT))
                .child(input),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(10.0))
                .w_full()
                .child(btn_secondary(text("取消"), move || {
                    ctx_cancel.rename_target.set(None)
                }))
                .child(btn_primary(text("保存名称"), move || {
                    ctx_save.save_rename_dialog();
                })),
        )
}

fn launch_profile_dialog(ctx: &UiCtx, client: &crate::models::ClientInstallation) -> View {
    let path = client.executable_path.clone();
    let family = match crate::client_catalog::normalize_client_id(&client.client_id) {
        "qmclient" => "qmclient",
        "teeworlds" => "teeworlds",
        _ => "ddnet",
    };
    let snapshot = ctx.snapshot.get();
    let profiles: Vec<_> = snapshot
        .config_profiles
        .iter()
        .filter(|profile| profile.client_id == family)
        .collect();
    let ctx_cancel = ctx.clone();
    let ctx_current = ctx.clone();
    let current_path = path.clone();
    let mut profile_buttons = view().flex().flex_col().gap_2().w_full();
    for profile in profiles {
        let profile_id = profile.id.clone();
        let label = if profile.is_active {
            format!("用「{}」启动（当前生效）", profile.display_name)
        } else {
            format!("用「{}」启动", profile.display_name)
        };
        let detail = profile
            .identity_summary
            .clone()
            .unwrap_or_else(|| "未识别玩家 ID".to_string());
        let ctx_action = ctx.clone();
        let action_path = path.clone();
        profile_buttons = profile_buttons.child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .w_full()
                .child(t_dim(detail, 11.0))
                .child(btn_secondary(text(label), move || {
                    ctx_action.launch_profile_target.set(None);
                    request_launch(&ctx_action, &action_path, Some(profile_id.clone()));
                })),
        );
    }
    dialog_panel(520.0)
        .child(dialog_header("选择启动配置"))
        .child(t_title("本次启动使用哪个配置？", 21.0))
        .child(t_body(
            format!(
                "{}（{}）。启动前会切换共享配置到所选方案，不会把配置绑定到版本实例。",
                client.display_name, client.executable_path
            ),
            13.0,
        ))
        .child(notice_box(
            "配置方案是共享的全局档案；同一客户端家族已有实例运行时不能切换配置。".to_string(),
            ACCENT,
            ACCENT_TINT,
            ACCENT_LINE,
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .w_full()
                .child(t_body("沿用当前活动配置启动", 12.5))
                .child(btn_primary(text("启动"), move || {
                    ctx_current.launch_profile_target.set(None);
                    request_launch(&ctx_current, &current_path, None);
                })),
        )
        .child(
            scroll()
                .scrollbar(false)
                .max_h(px(360.0))
                .w_full()
                .child(profile_buttons),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(10.0))
                .w_full()
                .child(btn_secondary(text("取消"), move || {
                    ctx_cancel.launch_profile_target.set(None)
                })),
        )
}

fn request_launch(ctx: &UiCtx, path: &str, profile_id: Option<String>) {
    if ctx.launching.get_untracked() {
        return;
    }
    ctx.launching.set(true);
    let request = match profile_id {
        Some(profile_id) => BackendRequest::LaunchClientWithProfile {
            path: path.to_string(),
            profile_id: Some(profile_id),
        },
        None => BackendRequest::LaunchClient {
            path: path.to_string(),
        },
    };
    if !ctx.request(request) {
        ctx.launching.set(false);
    }
}

fn remove_dialog(ctx: &UiCtx, client: &crate::models::ClientInstallation) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_record = ctx.clone();
    let ctx_delete = ctx.clone();
    let client_id = client.id.clone();
    let delete_id = client.id.clone();
    let managed = client.manager_owned;
    let is_default = client.is_default;
    let title = if managed {
        "处理受管版本实例？"
    } else {
        "移除客户端记录？"
    };
    let message = if managed {
        format!(
            "{} 是受管实例（{}）。",
            client.display_name, client.install_dir
        )
    } else {
        format!(
            "将把 {}（{}）从启动器列表移除。",
            client.display_name, client.install_dir
        )
    };
    let notice = if managed && is_default {
        "这是当前默认实例，删除程序文件前请先把默认启动切换到其它实例。仅移除记录不会删除程序文件。"
    } else if managed {
        "仅移除记录：保留程序文件、配置方案与备份。删除实例与文件：只删除受管程序目录 <data>/instances/<客户端>/<版本>，不会删除配置方案、账号、自动备份与安装历史。"
    } else {
        "只移除注册表记录，不会删除磁盘上的客户端文件；如果它原本是默认客户端，默认启动会被清空。"
    };
    let mut buttons = view()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(10.0))
        .w_full()
        .child(btn_secondary(text("取消"), move || {
            ctx_cancel.confirm_remove.set(None)
        }));
    buttons = buttons.child(if managed {
        btn_secondary(text("仅移除记录"), move || {
            ctx_record.request(BackendRequest::RemoveClient {
                id: client_id.clone(),
            });
            ctx_record.confirm_remove.set(None);
        })
        .into_element()
    } else {
        btn_danger(text("移除记录"), move || {
            ctx_record.request(BackendRequest::RemoveClient {
                id: client_id.clone(),
            });
            ctx_record.confirm_remove.set(None);
        })
        .into_element()
    });
    if managed && !is_default {
        buttons = buttons.child(btn_danger(text("删除实例与文件"), move || {
            ctx_delete.request(BackendRequest::DeleteManagedInstance {
                id: delete_id.clone(),
            });
            ctx_delete.confirm_remove.set(None);
        }));
    }
    dialog_panel(520.0)
        .child(dialog_header("移除客户端"))
        .child(t_title(title, 21.0))
        .child(t_body(message, 13.0))
        .child(notice_box(
            notice.to_string(),
            YELLOW,
            YELLOW_TINT,
            YELLOW_LINE,
        ))
        .child(buttons)
}

fn rollback_dialog(ctx: &UiCtx, record: &crate::models::InstallHistoryRecord) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_confirm = ctx.clone();
    let history_id = record.id.clone();
    dialog_panel(520.0)
        .child(dialog_header("回滚安装"))
        .child(t_title("回滚这次安装？", 21.0))
        .child(t_body(
            format!(
                "将把客户端恢复到安装 v{} 之前的文件状态。回滚前请关闭正在运行的客户端。",
                record.version
            ),
            13.0,
        ))
        .child(notice_box(
            record
                .rollback_path
                .clone()
                .map(|path| format!("回滚目录：{path}"))
                .unwrap_or_else(|| "没有可用的回滚目录。".to_string()),
            YELLOW,
            YELLOW_TINT,
            YELLOW_LINE,
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(10.0))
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
    dialog_panel(520.0)
        .child(dialog_header("关闭启动器"))
        .child(t_title("要退出启动器吗？", 21.0))
        .child(t_body(
            "当前关闭行为设为「每次询问」。可以隐藏到系统托盘仅保留托盘图标继续运行，也可以直接退出。",
            13.0,
        ))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(10.0))
                .w_full()
                .child(btn_quiet(text("取消"), move || {
                    ctx_cancel.close_confirm.set(false)
                }))
                .child(btn_secondary(text("最小化到托盘"), move || {
                    ctx_min.close_confirm.set(false);
                    ctx_min.hide_to_tray_with_animation();
                }))
                .child(btn_danger(text("退出启动器"), move || {
                    ctx_exit.close_confirm.set(false);
                    ctx_exit.quit_with_animation();
                })),
        )
}
