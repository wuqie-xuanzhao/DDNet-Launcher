//! 配置方案敏感操作确认弹窗。

use super::{dialog_header, dialog_panel, notice_box};
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::config_confirm::ConfigConfirm;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 配置方案导出或机器本地文件确认弹窗。
pub(super) fn config_confirm_dialog(ctx: &UiCtx, confirm: &ConfigConfirm) -> View {
    let (title, body) = match confirm {
        ConfigConfirm::Export { display_name, .. } => (
            "确认导出配置",
            format!(
                "“{display_name}”包含明文凭据、设置或配置包内容。导出文件未加密，请妥善保管，切勿上传到不可信位置。"
            ),
        ),
        ConfigConfirm::ApplyMachineLocal { display_name, .. } => (
            "机器本地文件确认",
            format!(
                "“{display_name}”包含与当前机器绑定的文件（如 voice_machine_id.txt）。默认不会写入本机已有标识，请选择应用方式。"
            ),
        ),
        ConfigConfirm::RestoreMachineLocal { .. } => (
            "切机恢复确认",
            "该备份包含与机器绑定的文件（如 voice_machine_id.txt）。默认保留本机现有标识，请选择恢复方式。"
                .to_string(),
        ),
    };
    let cancel_ctx = ctx.clone();
    let primary = confirm_buttons(ctx, confirm);
    dialog_panel(520.0)
        .child(dialog_header(title))
        .child(t_title(title, 20.0))
        .child(t_body(body, 12.5))
        .child(notice_box(
            "凭据文件只会在本机配置目录内使用，不会出现在日志或诊断内容中。".to_string(),
            ACCENT,
            ACCENT_TINT,
            ACCENT_LINE,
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
                    cancel_ctx.config_confirm.set(None);
                }))
                .child(primary),
        )
}

fn confirm_buttons(ctx: &UiCtx, confirm: &ConfigConfirm) -> AnyElement {
    match confirm {
        ConfigConfirm::Export { profile_id, .. } => {
            let ctx_ok = ctx.clone();
            let id = profile_id.clone();
            btn_primary(text("仍要导出"), move || {
                ctx_ok.config_confirm.set(None);
                ctx_ok.request(BackendRequest::ExportConfigProfile {
                    profile_id: id.clone(),
                });
            })
            .into_element()
        }
        ConfigConfirm::ApplyMachineLocal { profile_id, .. } => {
            let ctx_skip = ctx.clone();
            let id_skip = profile_id.clone();
            let ctx_include = ctx.clone();
            let id_include = profile_id.clone();
            view()
                .flex()
                .flex_row()
                .gap_2()
                .child(btn_secondary(text("仅应用其他配置"), move || {
                    ctx_skip.config_confirm.set(None);
                    ctx_skip.request(BackendRequest::ApplyConfigProfile {
                        profile_id: id_skip.clone(),
                        allow_machine_local: false,
                    });
                }))
                .child(btn_primary(text("包含机器文件应用"), move || {
                    ctx_include.config_confirm.set(None);
                    ctx_include.request(BackendRequest::ApplyConfigProfile {
                        profile_id: id_include.clone(),
                        allow_machine_local: true,
                    });
                }))
                .into_element()
        }
        ConfigConfirm::RestoreMachineLocal {
            client_id,
            backup_id,
        } => {
            let ctx_skip = ctx.clone();
            let client_skip = client_id.clone();
            let backup_skip = backup_id.clone();
            let ctx_include = ctx.clone();
            let client_include = client_id.clone();
            let backup_include = backup_id.clone();
            view()
                .flex()
                .flex_row()
                .gap_2()
                .child(btn_secondary(text("仅恢复其他配置"), move || {
                    ctx_skip.config_confirm.set(None);
                    ctx_skip.request(BackendRequest::RestoreConfigBackup {
                        client_id: client_skip.clone(),
                        backup_id: backup_skip.clone(),
                        allow_machine_local: false,
                    });
                }))
                .child(btn_primary(text("包含机器文件恢复"), move || {
                    ctx_include.config_confirm.set(None);
                    ctx_include.request(BackendRequest::RestoreConfigBackup {
                        client_id: client_include.clone(),
                        backup_id: backup_include.clone(),
                        allow_machine_local: true,
                    });
                }))
                .into_element()
        }
    }
}
