//! 存储与备份相关确认弹窗：恢复备份与删除备份。

use super::{dialog_header, dialog_panel, notice_box};
use crate::service::BackupEntry;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 恢复备份确认弹窗（危险操作，不响应遮罩点击）。
pub(super) fn restore_backup_dialog(ctx: &UiCtx, entry: &BackupEntry) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_confirm = ctx.clone();
    let backup_id = entry.id.clone();
    let include_state = match (entry.has_launcher_state, entry.has_config_profiles) {
        (true, true) => "数据库、启动器配置与配置方案（含凭据）",
        (true, false) => "数据库与启动器配置",
        (false, true) => "数据库与配置方案（含凭据）",
        (false, false) => "数据库（备份不含启动器配置与配置方案）",
    };
    dialog_panel(540.0)
        .child(dialog_header("恢复备份"))
        .child(t_title("从这份备份恢复？", 21.0))
        .child(t_body(
            format!(
                "将用备份 {} 覆盖当前{}，大小约 {}。",
                entry.id,
                include_state,
                format_bytes(entry.size_bytes)
            ),
            13.0,
        ))
        .child(notice_box(
            "会覆盖客户端记录、应用设置、安装历史、游玩记录、启动器配置与配置方案（包含 QmClient 凭据文件）；磁盘上的客户端目录不受影响。请先关闭正在运行的游戏，并等待正在进行的下载或安装任务结束。"
                .to_string(),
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
                    ctx_cancel.confirm_restore_backup.set(None)
                }))
                .child(btn_danger(text("确认恢复"), move || {
                    ctx_confirm.confirm_restore_backup.set(None);
                    ctx_confirm.request_restore_backup(&backup_id);
                })),
        )
}

/// 删除备份确认弹窗（危险操作，不响应遮罩点击）。
pub(super) fn delete_backup_dialog(ctx: &UiCtx, entry: &BackupEntry) -> View {
    let ctx_cancel = ctx.clone();
    let ctx_confirm = ctx.clone();
    let backup_id = entry.id.clone();
    dialog_panel(520.0)
        .child(dialog_header("删除备份"))
        .child(t_title("删除这份备份？", 21.0))
        .child(t_body(
            format!(
                "将删除备份目录 {}（约 {}）及其中的数据库快照与配置，删除后无法恢复。",
                entry.id,
                format_bytes(entry.size_bytes)
            ),
            13.0,
        ))
        .child(notice_box(
            "只会删除这份备份，不影响当前应用数据与已登记的客户端。".to_string(),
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
                    ctx_cancel.confirm_delete_backup.set(None)
                }))
                .child(btn_danger(text("删除备份"), move || {
                    ctx_confirm.confirm_delete_backup.set(None);
                    ctx_confirm.request_delete_backup(&backup_id);
                })),
        )
}
