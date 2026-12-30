//! 客户端高级启动设置弹窗。

use super::{dialog_header, dialog_panel, notice_box};
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 高级启动设置弹窗主体。
pub(super) fn launch_options_dialog(
    ctx: &UiCtx,
    client: &crate::models::ClientInstallation,
) -> View {
    dialog_panel(620.0)
        .child(dialog_header("高级启动设置"))
        .child(t_title("高级启动设置", 21.0))
        .child(t_body(
            format!(
                "仅作用于 {}（{}）。环境变量只注入客户端进程，不修改系统环境。",
                client.display_name, client.executable_path
            ),
            12.5,
        ))
        .child(arguments_and_env_sections(ctx))
        .child(workdir_and_script_sections(ctx))
        .child(notice_box(
            "参数、环境变量、工作目录与本次脚本会持久化保存到客户端记录。".to_string(),
            ACCENT,
            ACCENT_TINT,
            ACCENT_LINE,
        ))
        .child(launch_options_actions(ctx))
}

fn arguments_and_env_sections(ctx: &UiCtx) -> View {
    let ctx_args = ctx.clone();
    let args_input = text_area(
        ctx.launch_options_arguments,
        "每行一个参数，例如：\nconnect\n127.0.0.1:8303",
        92.0,
        move |value| ctx_args.launch_options_arguments.set(value),
    );
    let ctx_env = ctx.clone();
    let env_input = text_area(
        ctx.launch_options_env,
        "每行一个环境变量，例如：\nDDNET_TEST=1",
        78.0,
        move |value| ctx_env.launch_options_env.set(value),
    );
    view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("额外启动参数", 12.5).text_color(TEXT))
                .child(args_input)
                .child(t_dim(
                    "参数按数组保存并原样传递，不要在一行里拼接多个参数；重复的 -f 会被拒绝。",
                    11.0,
                )),
        )
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("环境变量", 12.5).text_color(TEXT))
                .child(env_input)
                .child(t_dim(
                    "每行一个 KEY=VALUE；KEY 不能为空或包含 '='，重复 KEY 会被拒绝。",
                    11.0,
                )),
        )
}

fn workdir_and_script_sections(ctx: &UiCtx) -> View {
    let ctx_dir = ctx.clone();
    let dir_input = text_input(
        ctx.launch_options_working_dir,
        "可选：留空则使用客户端安装目录",
        move |value| ctx_dir.launch_options_working_dir.set(value),
    );
    let ctx_script = ctx.clone();
    let script_input = text_input(
        ctx.launch_options_script,
        "可选：本次启动使用 -f <绝对路径.cfg>",
        move |value| ctx_script.launch_options_script.set(value),
    );
    let ctx_pick = ctx.clone();
    let ctx_clear = ctx.clone();
    view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("工作目录", 12.5).text_color(TEXT))
                .child(dir_input)
                .child(t_dim(
                    "相对路径按客户端安装目录解析；目录必须存在。",
                    11.0,
                )),
        )
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(t_body("本次启动脚本", 12.5).text_color(TEXT))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(view().flex_1().child(script_input))
                        .child(btn_secondary(text("选择 .cfg…"), move || {
                            ctx_pick.pick_launch_config_script();
                        }))
                        .child(btn_quiet(text("清除"), move || {
                            ctx_clear.launch_options_script.set(String::new());
                        })),
                )
                .child(t_dim(
                    "本次启动脚本映射为 -f <绝对路径>，且不会回写当前活动配置方案；不能与“选择配置启动”同时使用。",
                    11.0,
                ))
                .child(restore_snapshot_toggle(ctx)),
        )
}

fn restore_snapshot_toggle(ctx: &UiCtx) -> View {
    let ctx_toggle = ctx.clone();
    let current = ctx.launch_options_restore_snapshot.get();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .gap_1()
                .min_w(px(0.0))
                .child(t_body("退出后恢复启动前配置快照", 12.5))
                .child(t_dim(
                    "仅对“本次启动脚本”会话生效；客户端退出后恢复启动前共享配置并同步活动方案。",
                    10.5,
                )),
        )
        .child(toggle_switch(
            current,
            "退出后恢复启动前配置快照",
            move || {
                ctx_toggle
                    .launch_options_restore_snapshot
                    .update(|value| *value = !*value);
            },
        ))
}

fn launch_options_actions(ctx: &UiCtx) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_save = ctx.clone();
    let saving = ctx.launch_options_saving.get();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(10.0))
        .w_full()
        .child(if saving {
            btn_secondary_disabled(text("取消")).into_element()
        } else {
            btn_secondary(text("取消"), move || {
                ctx_cancel.launch_options_target.set(None);
            })
            .into_element()
        })
        .child(if saving {
            btn_primary_disabled(text("正在保存…")).into_element()
        } else {
            btn_primary(text("保存启动设置"), move || {
                ctx_save.save_launch_options_dialog();
            })
            .into_element()
        })
}
