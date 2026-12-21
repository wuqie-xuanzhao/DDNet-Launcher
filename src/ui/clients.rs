//! 客户端管理页面。

use super::backend_bridge::BackendRequest;
use super::state::{UiCtx, UiPhase};
use super::theme::*;
use crate::models::{ClientConfidence, ClientHealth, ClientInstallSource, ClientInstallation};
use crate::service::events::ScanPhase;
use nsh_core::prelude::*;

/// 客户端管理页面。
pub(crate) fn clients_page(ctx: &UiCtx) -> View {
    let ctx_subtitle = ctx.clone();
    let ctx_actions = ctx.clone();
    let ctx_body = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(30.0))
        .pt(px(24.0))
        .pb(px(18.0))
        .gap_4()
        .child(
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
                        .gap_1()
                        .child(t_title("客户端管理", 24.0))
                        .child(dynamic(move || -> Vec<AnyElement> {
                            let clients = ctx_subtitle.snapshot.get().clients;
                            let default_name = clients
                                .iter()
                                .find(|client| client.is_default)
                                .map(|client| client.display_name.clone())
                                .unwrap_or_else(|| "未设置".to_string());
                            vec![t_body(
                                format!(
                                    "已登记 {} 个客户端 · 默认启动：{}。扫描常见位置，或手动添加已有目录。",
                                    clients.len(),
                                    default_name
                                ),
                                12.5,
                            )
                            .into_element()]
                        })),
                )
                .child(dynamic(move || -> Vec<AnyElement> {
                    let scanning = ctx_actions.scan.get().running;
                    if scanning {
                        let ctx_cancel = ctx_actions.clone();
                        vec![btn_secondary(
                            text("停止扫描"),
                            move || ctx_cancel.cancel_scan(),
                        )
                        .into_element()]
                    } else {
                        let ctx_scan = ctx_actions.clone();
                        let ctx_add = ctx_actions.clone();
                        vec![view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(btn_secondary(
                                text("添加目录"),
                                move || ctx_add.open_add_dialog(),
                            ))
                            .child(btn_primary(
                                text("扫描本机"),
                                move || ctx_scan.start_scan(),
                            ))
                            .into_element()]
                    }
                })),
        )
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    let mut items: Vec<AnyElement> = Vec::new();
                    let scan = ctx_body.scan.get();
                    if scan.running {
                        items.push(scan_card(&ctx_body, &scan).into_element());
                    }
                    let snapshot = ctx_body.snapshot.get();
                    if snapshot.clients.is_empty() {
                        items.push(empty_clients(&ctx_body).into_element());
                    } else {
                        for client in &snapshot.clients {
                            items.push(client_card(&ctx_body, client).into_element());
                        }
                    }
                    vec![view()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .w_full()
                        .pb(px(12.0))
                        .children(items)
                        .into_element()]
                })),
        )
}

fn scan_card(ctx: &UiCtx, scan: &super::state::ScanUi) -> View {
    let ctx_cancel = ctx.clone();
    let phase = match scan.phase {
        Some(ScanPhase::Started) => "准备扫描",
        Some(ScanPhase::Priority) => "快速扫描",
        Some(ScanPhase::Fallback) => "全盘回退",
        None => "扫描中",
    };
    let root = if scan.root.is_empty() {
        "正在准备扫描位置…".to_string()
    } else {
        scan.root.clone()
    };
    panel()
        .w_full()
        .p(px(16.0))
        .gap_3()
        .border_color(CYAN_LINE)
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
                        .child(badge(phase, CYAN, CYAN_TINT))
                        .child(t_body("正在扫描本机客户端", 13.0).text_color(TEXT)),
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
                .child(view().w(px(8.0)).h(px(8.0)).rounded_full().bg(CYAN))
                .child(t_dim(scan.note.clone(), 12.0)),
        )
}

fn empty_clients(ctx: &UiCtx) -> View {
    let ctx_scan = ctx.clone();
    let ctx_add = ctx.clone();
    let ctx_guide = ctx.clone();
    panel()
        .w_full()
        .p(px(28.0))
        .gap_4()
        .items_center()
        .child(logo_mark(54.0))
        .child(t_title("还没有登记客户端", 20.0))
        .child(
            t_body(
                "运行一次扫描会先检查 Steam、Program Files 和用户目录，必要时再回退全盘扫描；也可以直接添加已有目录。",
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
                .child(btn_primary(
                    text("扫描本机"),
                    move || ctx_scan.start_scan(),
                ))
                .child(btn_secondary(
                    text("添加目录"),
                    move || ctx_add.open_add_dialog(),
                ))
                .child(btn_quiet(
                    text("打开首次引导下载"),
                    move || {
                        ctx_guide.update_launcher(|state| state.restart_onboarding());
                        ctx_guide.locate_tab.set(super::state::LocateTab::Download);
                        ctx_guide.phase.set(UiPhase::Onboarding);
                        let target = ctx_guide.prepare_target.get_untracked();
                        ctx_guide.request(BackendRequest::ProbeDisk { path: target });
                    },
                )),
        )
}

fn client_card(ctx: &UiCtx, client: &ClientInstallation) -> View {
    let initial = client
        .display_name
        .chars()
        .next()
        .map(|ch| ch.to_string())
        .unwrap_or_else(|| "D".to_string());
    let ctx_default = ctx.clone();
    let ctx_launch = ctx.clone();
    let ctx_remove = ctx.clone();
    let client_id = client.id.clone();
    let executable = client.executable_path.clone();
    let healthy = client.health == ClientHealth::Ok;
    let can_launch = healthy && client.compatibility.can_launch;
    panel()
        .w_full()
        .p(px(18.0))
        .gap_3()
        .border_color(if client.is_default { CYAN_LINE } else { BORDER })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_4()
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(48.0))
                        .rounded_2xl()
                        .bg(if client.is_default { CYAN } else { PANEL_ALT })
                        .child(
                            text(initial)
                                .font_family(FONT_DISPLAY)
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(20.0))
                                .text_color(if client.is_default { INK } else { TEXT }),
                        ),
                )
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_2()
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
                                    badge("默认", CYAN, CYAN_TINT).into_element()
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
                                    confidence_label(&client.confidence),
                                    TEXT_SOFT,
                                    PANEL_ALT,
                                ))
                                .child(badge(
                                    source_label(&client.install_source),
                                    MUTED,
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
                                        .text_color(CYAN),
                                )
                                .child(t_dim("·", 11.0))
                                .child(
                                    t_mono(client.install_dir.clone(), 11.5)
                                        .number_of_lines(1u32)
                                        .truncate(),
                                ),
                        )
                        .child(
                            t_dim(format!("可执行文件：{}", client.executable_path), 11.0)
                                .number_of_lines(1u32)
                                .truncate(),
                        ),
                )
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(if can_launch {
                            btn_secondary(text("启动"), {
                                let ctx = ctx_launch.clone();
                                let path = executable.clone();
                                move || {
                                    ctx.request(BackendRequest::LaunchClient {
                                        path: path.clone(),
                                    });
                                }
                            })
                            .into_element()
                        } else {
                            btn_secondary(text("无法启动"), || {}).into_element()
                        })
                        .child(if !client.is_default && healthy {
                            btn_primary(text("设为默认"), {
                                let ctx = ctx_default.clone();
                                let id = client_id.clone();
                                move || {
                                    ctx.request(BackendRequest::SetDefaultClient {
                                        id: id.clone(),
                                    });
                                }
                            })
                            .into_element()
                        } else if client.is_default {
                            badge("当前默认", GREEN, GREEN_TINT).into_element()
                        } else {
                            view().into_element()
                        })
                        .child(btn_quiet(text("移除"), {
                            let ctx = ctx_remove.clone();
                            let target = client.clone();
                            move || ctx.confirm_remove.set(Some(target.clone()))
                        })),
                ),
        )
        .child(
            if !healthy
                || !client.missing_items.is_empty()
                || !client.compatibility.reasons.is_empty()
            {
                view()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w_full()
                    .p(px(10.0))
                    .rounded_lg()
                    .bg(if healthy { PANEL_ALT } else { RED_TINT })
                    .child(if !client.missing_items.is_empty() {
                        t_body(
                            format!("缺失项目：{}", client.missing_items.join("、")),
                            11.5,
                        )
                        .text_color(if healthy { TEXT_SOFT } else { RED })
                        .into_element()
                    } else {
                        view().into_element()
                    })
                    .child(if !client.compatibility.can_launch {
                        t_body(
                            client
                                .compatibility
                                .reasons
                                .first()
                                .map(|reason| reason.message.clone())
                                .unwrap_or_else(|| {
                                    "兼容性诊断未通过，当前平台可能无法启动。".to_string()
                                }),
                            11.5,
                        )
                        .text_color(YELLOW)
                        .into_element()
                    } else {
                        view().into_element()
                    })
                    .into_element()
            } else {
                view().into_element()
            },
        )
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
