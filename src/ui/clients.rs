//! 客户端管理页面。

use super::backend_bridge::BackendRequest;
use super::client_presentation::client_icon;
use super::icons::{icon, Icon};
use super::shell::PAGE_TOP_PADDING;
use super::state::{UiCtx, UiPhase};
use super::theme::*;
use crate::models::{
    ClientConfidence, ClientHealth, ClientInstallSource, ClientInstallation,
    SteamOverrideInspection, SteamOverrideState,
};
use crate::service::events::ScanPhase;
use nsh_base::button;
use nsh_core::prelude::*;

/// 客户端管理页面。
pub(crate) fn clients_page(ctx: &UiCtx) -> View {
    let ctx_body = ctx.clone();
    let ctx_enter = ctx.clone();
    let ctx_leave = ctx.clone();
    let ctx_drop = ctx.clone();
    let ctx_hint = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .on_file_drag_enter(move |_event: &nsh_core::element::FileDragEvent| {
            ctx_enter.clients_drag_hover.set(true);
        })
        .on_file_drag_leave(move |_: &()| {
            ctx_leave.clients_drag_hover.set(false);
        })
        .on_file_drop(move |event: &nsh_core::element::FileDropEvent| {
            ctx_drop.clients_drag_hover.set(false);
            ctx_drop.handle_dropped_files(event);
        })
        .child(clients_header(ctx))
        .child(dynamic(move || -> Vec<AnyElement> {
            clients_drag_hint(&ctx_hint)
        }))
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

fn clients_drag_hint(ctx: &UiCtx) -> Vec<AnyElement> {
    if !ctx.clients_drag_hover.get() {
        return Vec::new();
    }
    vec![view()
        .w_full()
        .p(px(14.0))
        .rounded_xl()
        .bg(ACCENT_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(ACCENT_LINE)
        .gap_1()
        .child(t_body("松开以导入客户端目录", 13.0).text_color(ACCENT))
        .child(t_dim(
            "支持客户端目录或 DDNet.exe / Teeworlds.exe 等已识别可执行文件；压缩包请先解压，setup.exe 安装器请先安装完成。只登记路径，不移动原目录。",
            11.0,
        ))
        .into_element()]
}

fn clients_header(ctx: &UiCtx) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .w_full()
        .child(t_title("客户端管理", 28.0))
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
            let ctx_qm = ctx_actions.clone();
            vec![view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(btn_secondary(text("安装 QmClient"), move || {
                    ctx_qm.request(BackendRequest::InstallQmClientSetup);
                }))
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
        for group in group_clients(&snapshot.clients, snapshot.default_client.as_ref()) {
            let collapsed = ctx
                .clients_collapsed_groups
                .get()
                .iter()
                .any(|id| id == &group.client_id);
            items.push(clients_group_header(ctx, &group, collapsed).into_element());
            if !collapsed {
                for client in &group.clients {
                    items.push(client_card(ctx, client).into_element());
                }
            }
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

/// 客户端管理页的分组（同一 client_id 下的版本/来源实例）。
struct ClientsGroup {
    client_id: String,
    display_name: String,
    clients: Vec<ClientInstallation>,
}

/// 按客户端类型聚合实例；默认客户端所在分组排在最前，组内默认实例优先。
fn group_clients(
    clients: &[ClientInstallation],
    default_client: Option<&ClientInstallation>,
) -> Vec<ClientsGroup> {
    let mut groups: Vec<ClientsGroup> = Vec::new();
    for client in clients.iter().cloned() {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.client_id == client.client_id)
        {
            group.clients.push(client);
        } else {
            groups.push(ClientsGroup {
                client_id: client.client_id.clone(),
                display_name: client.display_name.clone(),
                clients: vec![client],
            });
        }
    }
    let default_group = default_client.map(|client| client.client_id.clone());
    for group in &mut groups {
        if let Some(default) = group.clients.iter().find(|client| client.is_default) {
            group.display_name = default.display_name.clone();
        }
    }
    groups.sort_by(|left, right| {
        let left_default = default_group.as_deref() == Some(left.client_id.as_str());
        let right_default = default_group.as_deref() == Some(right.client_id.as_str());
        right_default
            .cmp(&left_default)
            .then_with(|| left.display_name.cmp(&right.display_name))
    });
    for group in &mut groups {
        group.clients.sort_by(|left, right| {
            right
                .is_default
                .cmp(&left.is_default)
                .then_with(|| {
                    crate::version::compare_version_labels(
                        right.version.as_deref(),
                        left.version.as_deref(),
                    )
                })
                .then_with(|| left.install_dir.cmp(&right.install_dir))
        });
    }
    groups
}

fn clients_group_header(ctx: &UiCtx, group: &ClientsGroup, collapsed: bool) -> ButtonElement {
    let ctx_toggle = ctx.clone();
    let group_id = group.client_id.clone();
    let default_badge = group
        .clients
        .iter()
        .find(|client| client.is_default)
        .and_then(|client| client.version.clone());
    button()
        .expanded(Some(!collapsed))
        .accessibility_label(format!("切换 {} 实例分组", group.display_name))
        .on_press(move || {
            let mut collapsed_groups = ctx_toggle.clients_collapsed_groups.get_untracked();
            if let Some(index) = collapsed_groups.iter().position(|id| id == &group_id) {
                collapsed_groups.remove(index);
            } else {
                collapsed_groups.push(group_id.clone());
            }
            ctx_toggle.clients_collapsed_groups.set(collapsed_groups);
        })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap_3()
        .px(px(14.0))
        .py(px(10.0))
        .rounded_xl()
        .bg(TINT_06)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w(px(0.0))
                .child(icon(
                    if collapsed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    14.0,
                    TEXT_SOFT,
                ))
                .child(
                    t_body(group.display_name.clone(), 14.0)
                        .text_color(TEXT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1u32)
                        .truncate(),
                )
                .child(
                    text(group.client_id.clone())
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(ACCENT),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(if let Some(version) = default_badge {
                    badge(format!("默认 v{version}"), INK, ACCENT).into_element()
                } else {
                    view().into_element()
                })
                .child(badge(group.clients.len().to_string(), TEXT_SOFT, PANEL_ALT)),
        )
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
    let is_steam = matches!(client.install_source, ClientInstallSource::Steam);
    let steam_state = ctx
        .steam_overrides
        .get()
        .into_iter()
        .find(|(install_dir, _)| install_dir.eq_ignore_ascii_case(&client.install_dir))
        .map(|(_, inspection)| inspection.state);
    let third_party = is_steam_third_party(client);
    let show_notice = is_steam
        && match steam_state {
            None => third_party,
            Some(SteamOverrideState::Overridden) => true,
            Some(SteamOverrideState::Official | SteamOverrideState::Invalidated) => false,
        };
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
        .child(if is_steam {
            steam_override_panel(ctx, client)
        } else {
            view()
        })
        .child(if show_notice {
            steam_third_party_notice(
                client,
                matches!(steam_state, Some(SteamOverrideState::Overridden)),
            )
        } else {
            view()
        })
}

/// Steam 目录被替换为第三方客户端时给出覆盖风险提示。
fn is_steam_third_party(client: &ClientInstallation) -> bool {
    crate::client_catalog::normalize_client_id(&client.client_id) != "ddnet"
}

fn steam_third_party_notice(client: &ClientInstallation, override_active: bool) -> View {
    let title = if override_active {
        "Steam 目录当前被第三方客户端覆盖，Steam 更新/验证可能覆盖这些文件。".to_string()
    } else {
        format!(
            "Steam 更新/验证可能覆盖该第三方客户端文件（{}）。",
            client.display_name
        )
    };
    view()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(YELLOW_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(YELLOW_LINE)
        .gap_1()
        .child(t_body(title, 12.0).text_color(YELLOW))
        .child(t_dim(
            "当前来源仍标记为 Steam；启动器不会静默触发 Steam 更新。需要替换时请先点击「检查 Steam 覆盖」，覆盖前会备份当前目录内容。",
            11.0,
        ))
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
        .child(client_icon(44.0))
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
    let ctx_pick_profile = ctx.clone();
    let ctx_remove = ctx.clone();
    let ctx_rename = ctx.clone();
    let ctx_options = ctx.clone();
    let client_id = client.id.clone();
    let executable = client.executable_path.clone();
    let can_launch = healthy && client.compatibility.can_launch;
    let launching = ctx.launching.get();
    let family = match crate::client_catalog::normalize_client_id(&client.client_id) {
        "qmclient" => "qmclient",
        "teeworlds" => "teeworlds",
        _ => "ddnet",
    };
    let has_profiles = ctx
        .snapshot
        .get()
        .config_profiles
        .iter()
        .any(|profile| profile.client_id == family);
    let profile_target = client.clone();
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
        .child(if can_launch && has_profiles && !launching {
            btn_quiet(text("选择配置启动…"), move || {
                ctx_pick_profile
                    .launch_profile_target
                    .set(Some(profile_target.clone()));
            })
            .into_element()
        } else {
            view().into_element()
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
        .child(btn_quiet(text("高级启动"), {
            let target = client.clone();
            move || {
                ctx_options.open_launch_options_dialog(&target);
            }
        }))
        .child(btn_quiet(text("重命名"), {
            let target = client.clone();
            move || {
                ctx_rename.open_rename_dialog(&target);
            }
        }))
        .child(btn_quiet(
            text(if client.manager_owned {
                "移除 / 删除"
            } else {
                "移除"
            }),
            {
                let target = client.clone();
                move || {
                    ctx_remove.confirm_remove.set(Some(target.clone()));
                }
            },
        ))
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

fn steam_override_panel(ctx: &UiCtx, client: &ClientInstallation) -> View {
    let inspection = ctx
        .steam_overrides
        .get()
        .into_iter()
        .find(|(install_dir, _)| install_dir.eq_ignore_ascii_case(&client.install_dir))
        .map(|(_, inspection)| inspection);
    let inspect_ctx = ctx.clone();
    let install_dir = client.install_dir.clone();
    let inspect_button = btn_quiet(
        text(if inspection.is_some() {
            "重新检查"
        } else {
            "检查 Steam 覆盖"
        }),
        move || {
            inspect_ctx.request(BackendRequest::InspectSteamOverride {
                install_dir: install_dir.clone(),
            });
        },
    );
    match inspection {
        None => panel_alt_row(
            "Steam 第三方覆盖",
            "未检查。默认不修改 Steam 目录；主动覆盖前会备份官方文件。",
            inspect_button,
        ),
        Some(inspection) => steam_override_checked_row(ctx, client, inspection, inspect_button),
    }
}

fn panel_alt_row(title: &str, message: &str, action: impl IntoElement) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(TINT_06)
        .child(
            view()
                .flex()
                .flex_col()
                .gap_1()
                .child(t_body(title.to_string(), 12.5).text_color(TEXT))
                .child(t_dim(message.to_string(), 11.0)),
        )
        .child(action)
}

fn steam_override_checked_row(
    ctx: &UiCtx,
    client: &ClientInstallation,
    inspection: SteamOverrideInspection,
    inspect_button: ButtonElement,
) -> View {
    let install_ctx = ctx.clone();
    let pick_install_dir = client.install_dir.clone();
    let pick_initial = client.install_dir.clone();
    let toggle = inspection.record.as_ref().map(|record| {
        let enabled = !record.auto_reapply;
        let install_dir = client.install_dir.clone();
        let ctx_toggle = ctx.clone();
        (record.auto_reapply, enabled, install_dir, ctx_toggle)
    });
    let restore = inspection
        .record
        .as_ref()
        .filter(|_| inspection.state == SteamOverrideState::Overridden)
        .map(|_| {
            let install_dir = client.install_dir.clone();
            let ctx_restore = ctx.clone();
            (install_dir, ctx_restore)
        });
    let reapply = inspection.record.as_ref().and_then(|record| {
        (inspection.state == SteamOverrideState::Invalidated).then(|| {
            let install_dir = client.install_dir.clone();
            let ctx_reapply = ctx.clone();
            let _ = record;
            (install_dir, ctx_reapply)
        })
    });
    let override_package = btn_secondary(text("覆盖为 Qm/Tater…"), move || {
        let Some(package_dir) = install_ctx
            .pick_existing_directory(&pick_initial, "选择 QmClient / TaterClient 客户端目录")
        else {
            return;
        };
        install_ctx.request(BackendRequest::InstallSteamOverride {
            install_dir: pick_install_dir.clone(),
            package_dir,
        });
    });
    let mut actions = view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_shrink_0();
    if let Some((install_dir, ctx_restore)) = restore {
        let restore = btn_quiet(text("恢复 Steam 官方"), move || {
            ctx_restore.request(BackendRequest::RestoreSteamOfficial {
                install_dir: install_dir.clone(),
            });
        });
        actions = actions.child(restore);
    }
    if let Some((install_dir, ctx_reapply)) = reapply {
        let reapply = btn_primary(text("重新覆盖"), move || {
            ctx_reapply.request(BackendRequest::ReapplySteamOverride {
                install_dir: install_dir.clone(),
            });
        });
        actions = actions.child(reapply);
    }
    if let Some((auto, enabled, install_dir, ctx_toggle)) = toggle {
        let toggle = btn_quiet(
            text(if auto {
                "自动重新覆盖：开"
            } else {
                "自动重新覆盖：关"
            }),
            move || {
                ctx_toggle.request(BackendRequest::SetSteamAutoReapply {
                    install_dir: install_dir.clone(),
                    enabled,
                });
            },
        );
        actions = actions.child(toggle);
    }
    actions = actions.child(override_package).child(inspect_button);
    let (state_text, color) = match inspection.state {
        SteamOverrideState::Official => ("Steam 官方", TEXT_SOFT),
        SteamOverrideState::Overridden => ("第三方覆盖生效中", GREEN),
        SteamOverrideState::Invalidated => ("覆盖已失效", YELLOW),
    };
    let status = format!("{} · {}", inspection.message, state_text);
    panel_alt_row("Steam 第三方覆盖", &status, actions)
        .child(
            t_dim(
                "默认不开启自动重新覆盖；开启后仅在检测到 Steam 更新失效且进程未运行时重写。"
                    .to_string(),
                10.5,
            )
            .text_color(color),
        )
        .flex_col()
}
