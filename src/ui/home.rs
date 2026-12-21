//! 启动台页面。

use super::backend_bridge::{AppSnapshot, BackendRequest};
use super::state::{Page, ToastTone, UiCtx};
use super::theme::*;
use crate::models::{ClientInstallation, InstallHistoryRecord, InstallHistoryStatus};
use crate::service::CreateShortcutsRequest;
use nsh_core::prelude::*;

/// 启动台页面。
pub(crate) fn home_page(ctx: &UiCtx) -> View {
    let ctx_header = ctx.clone();
    let ctx_content = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(30.0))
        .pt(px(24.0))
        .pb(px(18.0))
        .gap_5()
        .child(
            view()
                .flex()
                .flex_col()
                .gap_1()
                .child(t_title("启动台", 24.0))
                .child(dynamic(move || -> Vec<AnyElement> {
                    let name = ctx_header.launcher.get().player_name;
                    let subtitle = if name.trim().is_empty() {
                        "管理默认客户端、检查更新，然后一键开始游戏。".to_string()
                    } else {
                        format!(
                            "欢迎回来，{}。管理默认客户端、检查更新，然后一键开始游戏。",
                            name.trim()
                        )
                    };
                    vec![t_body(subtitle, 12.5).into_element()]
                })),
        )
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    vec![home_content(&ctx_content).into_element()]
                })),
        )
}

fn home_content(ctx: &UiCtx) -> View {
    let snapshot = ctx.snapshot.get();
    let launching = ctx.launching.get();
    view()
        .flex()
        .flex_col()
        .gap_4()
        .w_full()
        .pb(px(12.0))
        .child(hero_card(ctx, &snapshot, launching))
        .child(stats_row(&snapshot))
        .child(quick_actions(ctx, &snapshot))
        .child(recent_installs(&snapshot.history))
}

fn hero_card(ctx: &UiCtx, snapshot: &AppSnapshot, launching: bool) -> View {
    match &snapshot.default_client {
        Some(client) => default_client_hero(ctx, client, launching, snapshot.default_running),
        None => empty_hero(ctx),
    }
}

fn default_client_hero(
    ctx: &UiCtx,
    client: &ClientInstallation,
    launching: bool,
    running: bool,
) -> View {
    let ctx_launch = ctx.clone();
    let ctx_clients = ctx.clone();
    let ctx_updates = ctx.clone();
    let initial = client
        .display_name
        .chars()
        .next()
        .map(|ch| ch.to_string())
        .unwrap_or_else(|| "D".to_string());
    let launch_label = if launching {
        "正在启动…"
    } else if running {
        "游戏运行中"
    } else {
        "启动游戏"
    };
    panel()
        .w_full()
        .p(px(24.0))
        .gap_4()
        .border_color(CYAN_LINE)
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
                        .size(px(64.0))
                        .rounded_2xl()
                        .bg(CYAN)
                        .child(
                            text(initial)
                                .font_family(FONT_DISPLAY)
                                .font_weight(FontWeight::BLACK)
                                .text_size(px(28.0))
                                .text_color(INK),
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
                                .child(badge("默认客户端", CYAN, CYAN_TINT))
                                .child(health_badge(&client.health))
                                .child(if running {
                                    badge("运行中", GREEN, GREEN_TINT).into_element()
                                } else {
                                    badge("未运行", MUTED, PANEL_ALT).into_element()
                                }),
                        )
                        .child(t_title(client.display_name.clone(), 26.0))
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    t_mono(
                                        format!(
                                            "{} · {}",
                                            client.client_id,
                                            client.version.as_deref().unwrap_or("版本未知")
                                        ),
                                        12.0,
                                    )
                                    .text_color(CYAN),
                                )
                                .child(badge(confidence_label(client), MUTED, PANEL_ALT)),
                        )
                        .child(
                            t_mono(client.install_dir.clone(), 11.5)
                                .number_of_lines(1u32)
                                .truncate(),
                        ),
                ),
        )
        .child(divider())
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_4()
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .child(
                            t_dim(
                                if !client.compatibility.can_launch {
                                    "兼容性诊断提示：当前平台可能无法启动这个客户端，请检查目录或重新验证。"
                                } else {
                                    "点击启动会按当前注册信息重新验证目录，再打开 DDNet 客户端。"
                                },
                                11.5,
                            ),
                        )
                        .child(
                            t_dim(
                                format!("可执行文件：{}", client.executable_path),
                                10.5,
                            )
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
                        .child(btn_secondary(
                            text("客户端"),
                            move || ctx_clients.page.set(Page::Clients),
                        ))
                        .child(btn_secondary(
                            text("更新"),
                            move || ctx_updates.page.set(Page::Updates),
                        ))
                        .child(if launching || running || !client.compatibility.can_launch {
                            btn_secondary(text(launch_label), || {})
                        } else {
                            btn_primary(text(launch_label), move || {
                                if ctx_launch.launching.get_untracked() {
                                    return;
                                }
                                ctx_launch.launching.set(true);
                                ctx_launch.request(BackendRequest::LaunchDefaultClient);
                            })
                        }),
                ),
        )
}

fn confidence_label(client: &ClientInstallation) -> &'static str {
    match client.confidence {
        crate::models::ClientConfidence::Verified => "已验证",
        crate::models::ClientConfidence::Compatible => "兼容",
        crate::models::ClientConfidence::Partial => "部分匹配",
        crate::models::ClientConfidence::Unsupported => "不支持",
    }
}

fn empty_hero(ctx: &UiCtx) -> View {
    let ctx_scan = ctx.clone();
    let ctx_guide = ctx.clone();
    panel()
        .w_full()
        .p(px(26.0))
        .gap_4()
        .border_color(CYAN_LINE)
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_4()
                .child(logo_mark(56.0))
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(t_title("还没有默认客户端", 22.0))
                        .child(t_body(
                            "先扫描电脑上已有的 DDNet 客户端，或者重新打开引导下载一份官方最新版。",
                            12.5,
                        )),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(btn_primary(text("扫描本机客户端"), move || {
                    ctx_scan.start_scan();
                    ctx_scan.page.set(Page::Clients);
                }))
                .child(btn_secondary(text("打开首次引导"), move || {
                    ctx_guide.update_launcher(|state| state.restart_onboarding());
                    ctx_guide.locate_tab.set(super::state::LocateTab::Download);
                    ctx_guide.phase.set(super::state::UiPhase::Onboarding);
                    let target = ctx_guide.prepare_target.get_untracked();
                    ctx_guide.request(BackendRequest::ProbeDisk { path: target });
                })),
        )
}

fn stats_row(snapshot: &AppSnapshot) -> View {
    let latest = snapshot.history.first();
    let latest_text = latest
        .map(|record| {
            format!(
                "{} · {}",
                record.version,
                history_status_label(&record.status)
            )
        })
        .unwrap_or_else(|| "暂无安装记录".to_string());
    view()
        .flex()
        .flex_row()
        .gap_3()
        .w_full()
        .child(stat_card(
            "已登记客户端",
            format!("{}", snapshot.clients.len()),
            if snapshot.default_client.is_some() {
                "默认客户端已就绪".to_string()
            } else {
                "尚未设置默认客户端".to_string()
            },
        ))
        .child(stat_card(
            "安装历史",
            format!("{}", snapshot.history.len()),
            latest_text,
        ))
        .child(stat_card(
            "网络路由",
            route_label(&snapshot.settings.network_route),
            "可在设置里调整代理或镜像".to_string(),
        ))
}

fn stat_card(title: &'static str, value: String, hint: String) -> View {
    panel()
        .flex_1()
        .p(px(16.0))
        .gap_2()
        .child(t_dim(title, 11.5))
        .child(t_title(value, 22.0).text_color(TEXT))
        .child(t_dim(hint, 11.0).number_of_lines(1u32).truncate())
}

fn route_label(route: &Option<crate::models::NetworkRouteConfig>) -> String {
    match route.as_ref().map(|route| &route.mode) {
        None | Some(crate::models::NetworkRouteMode::Direct) => "直连".to_string(),
        Some(crate::models::NetworkRouteMode::AutoDetect) => "自动检测".to_string(),
        Some(crate::models::NetworkRouteMode::LocalProxy) => "本地代理".to_string(),
    }
}

fn quick_actions(ctx: &UiCtx, snapshot: &AppSnapshot) -> View {
    let default_client = snapshot.default_client.clone();
    let ctx_scan = ctx.clone();
    let ctx_add = ctx.clone();
    let ctx_shortcut = ctx.clone();
    let ctx_settings = ctx.clone();
    panel()
        .w_full()
        .p(px(18.0))
        .gap_3()
        .child(t_section("快速操作"))
        .child(
            view()
                .flex()
                .flex_row()
                .gap_3()
                .w_full()
                .child(quick_card(
                    "↺",
                    "扫描本机",
                    "扫描常见安装位置，必要时回退全盘。",
                    move || {
                        ctx_scan.start_scan();
                        ctx_scan.page.set(Page::Clients);
                    },
                ))
                .child(quick_card(
                    "＋",
                    "添加客户端目录",
                    "手动指定一个已有的 DDNet 目录。",
                    move || ctx_add.open_add_dialog(),
                ))
                .child(quick_card(
                    "▣",
                    "创建桌面快捷方式",
                    "为默认客户端创建桌面快捷方式。",
                    move || match &default_client {
                        Some(client) => {
                            ctx_shortcut.request(BackendRequest::CreateShortcuts {
                                request: CreateShortcutsRequest {
                                    executable_path: client.executable_path.clone(),
                                    working_dir: client.install_dir.clone(),
                                    display_name: client.display_name.clone(),
                                    desktop: true,
                                    start_menu: false,
                                },
                            });
                        }
                        None => ctx_shortcut.notify(
                            ToastTone::Error,
                            "还没有默认客户端，无法创建快捷方式。".to_string(),
                        ),
                    },
                ))
                .child(quick_card(
                    "⚙",
                    "打开设置",
                    "调整网络、更新源和启动行为。",
                    move || ctx_settings.page.set(Page::Settings),
                )),
        )
}

fn quick_card(
    icon: &'static str,
    title: &'static str,
    description: &'static str,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .flex()
        .flex_col()
        .flex_1()
        .gap_2()
        .p(px(14.0))
        .rounded_xl()
        .bg(PANEL_ALT)
        .border_1()
        .border_color(BORDER)
        .on_press(on_press)
        .hover(|s| s.bg(PANEL_HOVER).border_color(CYAN_LINE))
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded_lg()
                .bg(CYAN_TINT)
                .child(
                    text(icon)
                        .font_family(FONT_ICON)
                        .text_size(px(14.0))
                        .text_color(CYAN),
                ),
        )
        .child(
            t_body(title, 12.5)
                .text_color(TEXT)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(t_dim(description, 11.0).number_of_lines(2u32))
}

fn recent_installs(history: &[InstallHistoryRecord]) -> View {
    panel()
        .w_full()
        .p(px(18.0))
        .gap_3()
        .child(t_section("最近安装"))
        .child(if history.is_empty() {
            t_dim(
                "还没有安装记录。更新安装完成后会记录在这里，可用于回滚。",
                12.0,
            )
            .into_element()
        } else {
            view()
                .flex()
                .flex_col()
                .w_full()
                .gap_2()
                .children(history.iter().take(4).map(|record| {
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .p(px(10.0))
                        .rounded_lg()
                        .bg(PANEL_ALT)
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(
                                    t_mono(format!("v{}", record.version), 12.0).text_color(TEXT),
                                )
                                .child(t_dim(record.client_id.clone(), 11.0))
                                .child(t_dim(
                                    record
                                        .completed_at
                                        .clone()
                                        .unwrap_or_else(|| "时间未知".to_string()),
                                    10.5,
                                )),
                        )
                        .child(history_status_badge(&record.status))
                }))
                .into_element()
        })
}

/// 安装历史状态的中文标签。
pub(crate) fn history_status_label(status: &InstallHistoryStatus) -> &'static str {
    match status {
        InstallHistoryStatus::Completed => "已完成",
        InstallHistoryStatus::Failed => "失败",
        InstallHistoryStatus::RolledBack => "已回滚",
    }
}
