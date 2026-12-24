//! 设置页「客户端与快捷方式」分区：默认客户端目录、磁盘探测与快捷方式创建。

use super::{setting_stack_row, settings_group};
use crate::models::ClientInstallation;
use crate::paths;
use crate::service::CreateShortcutsRequest;
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::{ToastTone, UiCtx};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「客户端与快捷方式」分区。
pub(super) fn client_shortcut_section(ctx: &UiCtx) -> View {
    let ctx_shortcuts = ctx.clone();
    let ctx_probe = ctx.clone();
    let default_client = ctx.snapshot.get().default_client;
    let default_info = match &default_client {
        Some(client) => format!(
            "{} {} · {}",
            client.display_name,
            client.version.as_deref().unwrap_or("版本未知"),
            client.install_dir
        ),
        None => "尚未设置默认客户端；快捷方式与磁盘探测会使用默认安装目录。".to_string(),
    };
    let target_for_probe = default_client
        .as_ref()
        .map(|client| client.install_dir.clone())
        .unwrap_or_else(|| {
            paths::default_ddnet_client_dir()
                .to_string_lossy()
                .replace('\\', "/")
        });
    let ctx_desktop = ctx_shortcuts.clone();
    let ctx_start_menu = ctx_shortcuts.clone();
    let client_desktop = default_client.clone();
    let client_start_menu = default_client.clone();
    let info = view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(t_mono(default_info, 12.0))
        .child(disk_status_badges(ctx))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(btn_secondary(text("探测磁盘"), move || {
                    ctx_probe.request(BackendRequest::ProbeDisk {
                        path: target_for_probe.clone(),
                    });
                }))
                .child(btn_secondary(text("创建桌面快捷方式"), move || {
                    create_shortcut_for_client(&ctx_desktop, client_desktop.as_ref(), true, false);
                }))
                .child(btn_secondary(
                    text("创建开始菜单快捷方式"),
                    move || {
                        create_shortcut_for_client(
                            &ctx_start_menu,
                            client_start_menu.as_ref(),
                            false,
                            true,
                        );
                    },
                )),
        );
    settings_group(
        "客户端目录与快捷方式",
        vec![setting_stack_row(
            "当前默认客户端",
            "快捷方式始终针对当前默认客户端创建；移除客户端记录不会删除磁盘目录。",
            info,
        )],
    )
}

/// 默认客户端所在磁盘的状态徽章。
fn disk_status_badges(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        match ctx.disk_info.get() {
            Some(disk) => {
                let media = match disk.is_ssd {
                    Some(true) => "SSD",
                    Some(false) => "HDD",
                    None => "未知介质",
                };
                vec![view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(badge(
                        format!(
                            "可用 {} / 共 {}",
                            format_bytes(disk.free_bytes),
                            format_bytes(disk.total_bytes)
                        ),
                        TEXT_SOFT,
                        PANEL_ALT,
                    ))
                    .child(badge(media, ACCENT, ACCENT_TINT))
                    .into_element()]
            }
            None => vec![t_dim(
                "点击「探测磁盘」查看默认客户端所在磁盘的可用空间与介质类型。",
                11.0,
            )
            .into_element()],
        }
    })
    .into_element()
}

fn create_shortcut_for_client(
    ctx: &UiCtx,
    client: Option<&ClientInstallation>,
    desktop: bool,
    start_menu: bool,
) {
    let Some(client) = client else {
        ctx.notify(
            ToastTone::Error,
            "还没有默认客户端，请先在「客户端管理」里设置默认客户端。".to_string(),
        );
        return;
    };
    ctx.request(BackendRequest::CreateShortcuts {
        request: CreateShortcutsRequest {
            executable_path: client.executable_path.clone(),
            working_dir: client.install_dir.clone(),
            display_name: client.display_name.clone(),
            desktop,
            start_menu,
        },
    });
}
