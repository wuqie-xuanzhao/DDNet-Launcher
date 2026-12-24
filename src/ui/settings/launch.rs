//! 设置页「启动与关闭」分区。

use super::{
    draft_changed, draft_toggle_row, setting_label_marked, setting_note, setting_row_layout,
    settings_group, update_draft,
};
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「启动与关闭」分区。
pub(super) fn launch_section(ctx: &UiCtx) -> View {
    let rows = vec![
        setting_row_layout(
            setting_label_marked(
                "关闭主窗口时",
                "「最小化到托盘」会隐藏主窗口并只保留系统托盘图标；首次引导阶段会直接退出并保留当前引导进度。",
                draft_changed(ctx, |draft, saved| {
                    draft.close_behavior != saved.close_behavior
                }),
            ),
            close_behavior_selector(ctx),
        ),
        draft_toggle_row(
            ctx,
            "启动客户端后最小化启动器",
            "适合在游戏启动后把桌面让出来；游戏退出且下方选项开启时会自动恢复窗口。",
            |draft| draft.close_panel_after_launch,
            |draft, value| draft.close_panel_after_launch = value,
        ),
        draft_toggle_row(
            ctx,
            "退出游戏后显示启动器",
            "检测到被启动的客户端进程退出后，将最小化的启动器恢复并前置。",
            |draft| draft.exit_game_show_launcher,
            |draft, value| draft.exit_game_show_launcher = value,
        ),
        draft_toggle_row(
            ctx,
            "启动后自动检查更新",
            "进入主界面后自动检查默认客户端是否有新版本；首次引导阶段不触发。",
            |draft| draft.auto_check_updates,
            |draft, value| draft.auto_check_updates = value,
        ),
        draft_toggle_row(
            ctx,
            "开机自动启动",
            "写入当前用户的启动项（Windows 注册表 Run 键）。",
            |draft| draft.autostart,
            |draft, value| draft.autostart = value,
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("启动与关闭行为", rows))
        .child(setting_note("这些选项保存在本地设置中，保存后立即生效。"))
}

/// 关闭主窗口行为的分段选择器。
fn close_behavior_selector(ctx: &UiCtx) -> AnyElement {
    let ctx_close_mode = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let behavior = ctx_close_mode
            .settings_draft
            .get()
            .close_behavior
            .to_ascii_lowercase();
        let ctx_ask = ctx_close_mode.clone();
        let ctx_exit = ctx_close_mode.clone();
        let ctx_min = ctx_close_mode.clone();
        vec![segmented_control(
            360.0,
            vec![
                (
                    "每次询问",
                    behavior == "ask",
                    Box::new(move || {
                        update_draft(&ctx_ask, |draft| {
                            draft.close_behavior = "ask".to_string();
                        })
                    }),
                ),
                (
                    "直接退出",
                    behavior == "exit",
                    Box::new(move || {
                        update_draft(&ctx_exit, |draft| {
                            draft.close_behavior = "exit".to_string();
                        })
                    }),
                ),
                (
                    "最小化到托盘",
                    behavior == "minimize_to_tray" || behavior == "minimize",
                    Box::new(move || {
                        update_draft(&ctx_min, |draft| {
                            draft.close_behavior = "minimize_to_tray".to_string();
                        })
                    }),
                ),
            ],
        )
        .into_element()]
    })
    .into_element()
}
