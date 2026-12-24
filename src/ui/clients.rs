//! 客户端管理页面。

use super::backend_bridge::BackendRequest;
use super::shell::PAGE_TOP_PADDING;
use super::state::{UiCtx, UiPhase};
use super::theme::*;
use crate::models::{ClientConfidence, ClientHealth, ClientInstallSource, ClientInstallation};
use crate::service::events::ScanPhase;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

/// 客户端图标 RGBA（128×128，由官方 ddnet.exe 图标资源提取）。
const CLIENT_ICON_RGBA: &[u8] = include_bytes!("../../assets/ddnet_icon.rgba");
/// 客户端图标源边长（像素）。
const CLIENT_ICON_SIDE: u32 = 128;

/// 客户端管理页面。
pub(crate) fn clients_page(ctx: &UiCtx) -> View {
    let ctx_body = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(clients_header(ctx))
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    vec![clients_body(&ctx_body).into_element()]
                })),
        )
}

fn clients_header(ctx: &UiCtx) -> View {
    let ctx_subtitle = ctx.clone();
    view()
        .flex()
        .flex_row()
        .items_end()
        .justify_between()
        .gap_4()
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_title("客户端管理", 28.0))
                .child(dynamic(move || -> Vec<AnyElement> {
                    let clients = ctx_subtitle.snapshot.get().clients;
                    let default_name = clients
                        .iter()
                        .find(|client| client.is_default)
                        .map(|client| client.display_name.clone())
                        .unwrap_or_else(|| "未设置".to_string());
                    vec![t_body(
                        format!(
                            "已登记 {} 个客户端 · 默认启动：{}。扫描常见位置，或手动导入已有客户端目录。",
                            clients.len(),
                            default_name
                        ),
                        13.0,
                    )
                    .into_element()]
                })),
        )
        .child(clients_actions(ctx))
}

fn clients_actions(ctx: &UiCtx) -> AnyElement {
    let ctx_actions = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let scanning = ctx_actions.scan.get().running;
        if scanning {
            let ctx_cancel = ctx_actions.clone();
            vec![btn_secondary(text("停止扫描"), move || ctx_cancel.cancel_scan()).into_element()]
        } else {
            let ctx_scan = ctx_actions.clone();
            let ctx_add = ctx_actions.clone();
            vec![view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(btn_secondary(text("添加客户端"), move || {
                    ctx_add.open_add_dialog()
                }))
                .child(btn_primary(text("扫描本机"), move || {
                    ctx_scan.start_scan()
                }))
                .into_element()]
        }
    })
    .into_element()
}

fn clients_body(ctx: &UiCtx) -> View {
    let mut items: Vec<AnyElement> = Vec::new();
    let scan = ctx.scan.get();
    if scan.running {
        items.push(scan_card(ctx, &scan).into_element());
    }
    let snapshot = ctx.snapshot.get();
    if snapshot.clients.is_empty() {
        items.push(empty_clients(ctx).into_element());
    } else {
        for client in &snapshot.clients {
            items.push(client_card(ctx, client).into_element());
        }
    }
    view()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w_full()
        .pb(px(12.0))
        .children(items)
}

fn scan_card(ctx: &UiCtx, scan: &super::state::ScanUi) -> View {
    let ctx_cancel = ctx.clone();
    let phase = match scan.phase {
        Some(ScanPhase::Started) => "准备扫描",
        Some(ScanPhase::Scanning) => "常见位置扫描",
        None => "扫描中",
    };
    let root = if scan.root.is_empty() {
        "正在准备扫描位置…".to_string()
    } else {
        scan.root.clone()
    };
    panel()
        .w_full()
        .p(px(18.0))
        .gap_3()
        .border_color(ACCENT_LINE)
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(badge(phase, ACCENT, ACCENT_TINT))
                        .child(t_body("正在扫描本机客户端", 13.5).text_color(TEXT)),
                )
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(badge(format!("候选 {}", scan.found), TEXT_SOFT, PANEL_ALT))
                        .child(badge(
                            format!("已解析 {}", scan.scanned),
                            TEXT_SOFT,
                            PANEL_ALT,
                        ))
                        .child(btn_quiet(text("停止"), move || ctx_cancel.cancel_scan())),
                ),
        )
        .child(t_mono(root, 11.5).number_of_lines(1u32).truncate())
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded_full()
                        .bg(ACCENT)
                        .animate_pulse(),
                )
                .child(t_dim(scan.note.clone(), 12.0)),
        )
}

fn empty_clients(ctx: &UiCtx) -> View {
    let ctx_scan = ctx.clone();
    let ctx_add = ctx.clone();
    let ctx_guide = ctx.clone();
    panel()
        .w_full()
        .p(px(32.0))
        .gap_4()
        .items_center()
        .child(logo_mark(64.0))
        .child(t_title("还没有登记客户端", 21.0))
        .child(
            t_body(
                "运行一次扫描只检查 Steam、各盘 Games 与用户 Downloads/Desktop/Documents 等常见位置（限深，不扫全盘）；也可以直接添加已有客户端。",
                12.5,
            )
            .text_center(),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(btn_primary(text("扫描本机"), move || ctx_scan.start_scan()))
                .child(btn_secondary(text("添加客户端"), move || {
                    ctx_add.open_add_dialog()
                }))
                .child(btn_quiet(text("打开首次引导下载"), move || {
                    ctx_guide.update_launcher(|state| state.restart_onboarding());
                    ctx_guide.locate_tab.set(super::state::LocateTab::Download);
                    ctx_guide.phase.set(UiPhase::Onboarding);
                    let target = ctx_guide.prepare_target.get_untracked();
                    ctx_guide.request(BackendRequest::ProbeDisk { path: target });
                })),
        )
}

fn client_card(ctx: &UiCtx, client: &ClientInstallation) -> View {
    let healthy = client.health == ClientHealth::Ok;
    panel()
        .w_full()
        .p(px(18.0))
        .gap(px(12.0))
        .border_color(if client.is_default {
            BORDER_STRONG
        } else {
            BORDER
        })
        .child(client_main_row(ctx, client, healthy))
        .child(client_detail_box(client, healthy))
}

fn client_main_row(ctx: &UiCtx, client: &ClientInstallation, healthy: bool) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .w_full()
        .child(client_avatar(client))
        .child(client_summary(client))
        .child(client_actions(ctx, client, healthy))
}

fn client_avatar(client: &ClientInstallation) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(52.0))
        .flex_shrink_0()
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(if client.is_default { ACCENT } else { PANEL_ALT })
        .child(
            image(ImageSrc::rgba(
                CLIENT_ICON_SIDE,
                CLIENT_ICON_SIDE,
                CLIENT_ICON_RGBA,
            ))
            .w(px(44.0))
            .h(px(44.0))
            .object_fit(ResizeMode::Contain),
        )
}

fn client_summary(client: &ClientInstallation) -> View {
    let confidence = confidence_label(&client.confidence);
    let source = source_label(&client.install_source);
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .flex_1()
        .min_w(px(0.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(t_title(client.display_name.clone(), 18.0))
                .child(if client.is_default {
                    badge("默认", INK, ACCENT).into_element()
                } else {
                    view().into_element()
                })
                .child(health_badge(&client.health))
                .child(badge(
                    format!("v{}", client.version.as_deref().unwrap_or("未知")),
                    TEXT_SOFT,
                    PANEL_ALT,
                ))
                .child(badge(
                    if client.manager_owned {
                        "受管实例"
                    } else {
                        "外部实例"
                    },
                    TEXT_SOFT,
                    PANEL_ALT,
                ))
                .child(badge(
                    match client.profile_mode {
                        crate::models::ClientProfileMode::Isolated => "独立配置",
                        crate::models::ClientProfileMode::Shared => "共享配置",
                    },
                    TEXT_SOFT,
                    PANEL_ALT,
                )),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(client.client_id.clone())
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(ACCENT),
                )
                .child(t_dim("·", 11.0))
                .child(
                    t_mono(client.install_dir.clone(), 11.5)
                        .number_of_lines(1u32)
                        .truncate(),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .w_full()
                .child(
                    t_dim(format!("可执行文件：{}", client.executable_path), 11.0)
                        .number_of_lines(1u32)
                        .truncate()
                        .flex_1()
                        .min_w(px(0.0)),
                )
                .child(t_dim(format!("{confidence} · {source}"), 10.5).flex_shrink_0()),
        )
}

fn client_actions(ctx: &UiCtx, client: &ClientInstallation, healthy: bool) -> View {
    let ctx_default = ctx.clone();
    let ctx_launch = ctx.clone();
    let ctx_remove = ctx.clone();
    let ctx_rename = ctx.clone();
    let client_id = client.id.clone();
    let executable = client.executable_path.clone();
    let can_launch = healthy && client.compatibility.can_launch;
    let launching = ctx.launching.get();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(if !can_launch {
            btn_secondary_disabled(text("无法启动")).into_element()
        } else if launching {
            btn_secondary_disabled(text("正在启动…")).into_element()
        } else {
            btn_secondary(text("启动"), move || {
                if ctx_launch.launching.get_untracked() {
                    return;
                }
                ctx_launch.launching.set(true);
                if !ctx_launch.request(BackendRequest::LaunchClient {
                    path: executable.clone(),
                }) {
                    ctx_launch.launching.set(false);
                }
            })
            .into_element()
        })
        .child(if !client.is_default {
            if can_launch {
                btn_primary(text("设为默认"), move || {
                    ctx_default.request(BackendRequest::SetDefaultClient {
                        id: client_id.clone(),
                    });
                })
                .into_element()
            } else {
                btn_secondary_disabled(text("不可设为默认")).into_element()
            }
        } else if client.is_default {
            badge("当前默认", GREEN, GREEN_TINT).into_element()
        } else {
            view().into_element()
        })
        .child(btn_quiet(text("重命名"), {
            let target = client.clone();
            move || {
                ctx_rename.open_rename_dialog(&target);
            }
        }))
        .child(btn_quiet(text("移除"), {
            let target = client.clone();
            move || {
                ctx_remove.confirm_remove.set(Some(target.clone()));
            }
        }))
}

fn client_detail_box(client: &ClientInstallation, healthy: bool) -> View {
    let has_detail =
        !healthy || !client.missing_items.is_empty() || !client.compatibility.reasons.is_empty();
    if !has_detail {
        return view();
    }
    let mut messages: Vec<AnyElement> = Vec::new();
    if !client.missing_items.is_empty() {
        messages.push(
            t_body(
                format!("缺失项目：{}", client.missing_items.join("、")),
                11.5,
            )
            .text_color(if healthy { TEXT_SOFT } else { RED })
            .into_element(),
        );
    }
    if !client.compatibility.can_launch {
        messages.push(
            t_body(
                client
                    .compatibility
                    .reasons
                    .first()
                    .map(|reason| reason.message.clone())
                    .unwrap_or_else(|| "兼容性诊断未通过，当前平台可能无法启动。".to_string()),
                11.5,
            )
            .text_color(YELLOW)
            .into_element(),
        );
    }
    view()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(if healthy { TINT_06 } else { RED_TINT })
        .children(messages)
}

fn confidence_label(confidence: &ClientConfidence) -> &'static str {
    match confidence {
        ClientConfidence::Verified => "已验证",
        ClientConfidence::Compatible => "兼容",
        ClientConfidence::Partial => "部分匹配",
        ClientConfidence::Unsupported => "不支持",
    }
}

fn source_label(source: &ClientInstallSource) -> &'static str {
    match source {
        ClientInstallSource::OfficialDownload => "官方下载",
        ClientInstallSource::Steam => "Steam",
        ClientInstallSource::Manual => "手动添加",
        ClientInstallSource::Manager => "启动器安装",
    }
}
