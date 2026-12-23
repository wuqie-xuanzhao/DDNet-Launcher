//! 启动台页面。

use super::backend_bridge::{AppSnapshot, BackendRequest};
use super::icons::Icon;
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
        .px(px(34.0))
        .pt(px(30.0))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_title("启动台", 28.0))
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
                    vec![t_body(subtitle, 13.0).into_element()]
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
        .flex_row()
        .items_start()
        .gap(px(18.0))
        .w_full()
        .pb(px(12.0))
        .child(hero_card(ctx, &snapshot, launching))
        .child(
            view()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(16.0))
                .child(stats_row(&snapshot))
                .child(quick_actions(ctx, &snapshot))
                .child(recent_installs(&snapshot.history)),
        )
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
    panel()
        .flex_shrink_0()
        .w(px(360.0))
        .min_h(px(452.0))
        .p(px(22.0))
        .gap(px(14.0))
        .bg_linear_to_br()
        .gradient_from(PANEL)
        .gradient_to(PANEL_ALT)
        .child(hero_status_row(client, running))
        .child(hero_identity(client))
        .child(hero_launch_button(ctx, client, launching, running))
        .child(
            t_dim(
                if client.health != crate::models::ClientHealth::Ok {
                    "目录结构不完整，请到「客户端管理」重新校验或重新添加客户端。"
                } else if !client.compatibility.can_launch {
                    "兼容性诊断提示：当前平台可能无法启动这个客户端，请检查目录或重新验证。"
                } else {
                    "点击启动会按当前注册信息重新验证目录，再打开 DDNet 客户端。"
                },
                11.0,
            )
            .text_center(),
        )
        .child(hero_nav_actions(ctx))
}

fn hero_status_row(client: &ClientInstallation, running: bool) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(badge("默认客户端", INK, ACCENT))
                .child(health_badge(&client.health))
                .child(if running {
                    badge("运行中", CYAN, CYAN_TINT).into_element()
                } else {
                    badge("未运行", MUTED, PANEL_ALT).into_element()
                }),
        )
}

fn hero_identity(client: &ClientInstallation) -> View {
    let initial = client
        .display_name
        .chars()
        .next()
        .map(|ch| ch.to_string())
        .unwrap_or_else(|| "D".to_string());
    view()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .flex_1()
        .gap(px(10.0))
        .py(px(8.0))
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .size(px(88.0))
                .rounded(px(28.0))
                .bg_linear_to_br()
                .gradient_from(CYAN)
                .gradient_to(ACCENT)
                .shadow_2xl()
                .shadow_color(CYAN_TINT)
                .child(
                    text(initial)
                        .font_family(FONT_DISPLAY)
                        .font_weight(FontWeight::BLACK)
                        .text_size(px(36.0))
                        .text_color(INK),
                ),
        )
        .child(t_title(client.display_name.clone(), 22.0).text_center())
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
                        11.5,
                    )
                    .text_color(MUTED),
                )
                .child(badge(confidence_label(client), TEXT_SOFT, PANEL_ALT)),
        )
        .child(
            t_mono(client.install_dir.clone(), 10.5)
                .text_color(MUTED)
                .number_of_lines(1u32)
                .truncate(),
        )
}

fn hero_launch_button(
    ctx: &UiCtx,
    client: &ClientInstallation,
    launching: bool,
    running: bool,
) -> AnyElement {
    let label = if launching {
        "正在启动…"
    } else if running {
        "游戏运行中"
    } else if client.health != crate::models::ClientHealth::Ok {
        "目录不完整"
    } else {
        "启动游戏"
    };
    if launching
        || running
        || client.health != crate::models::ClientHealth::Ok
        || !client.compatibility.can_launch
    {
        return disabled_action(label).into_element();
    }
    let ctx_launch = ctx.clone();
    btn_primary(text(label), move || {
        if ctx_launch.launching.get_untracked() {
            return;
        }
        ctx_launch.launching.set(true);
        ctx_launch.request(BackendRequest::LaunchDefaultClient);
    })
    .w_full()
    .h(px(48.0))
    .into_element()
}

fn hero_nav_actions(ctx: &UiCtx) -> View {
    let ctx_clients = ctx.clone();
    let ctx_updates = ctx.clone();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .child(
            btn_secondary(text("客户端管理"), move || {
                ctx_clients.go_to_page(Page::Clients)
            })
            .flex_1(),
        )
        .child(
            btn_secondary(text("更新与下载"), move || {
                ctx_updates.go_to_page(Page::Updates)
            })
            .flex_1(),
        )
}

fn disabled_action(label: &'static str) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(48.0))
        .rounded_full()
        .bg(rgba(0xffffff0a))
        .border_1()
        .border_color(BORDER)
        .text_color(MUTED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text(label))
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
        .flex_shrink_0()
        .w(px(360.0))
        .min_h(px(452.0))
        .p(px(24.0))
        .items_center()
        .justify_center()
        .gap_4()
        .bg_linear_to_br()
        .gradient_from(PANEL)
        .gradient_to(PANEL_ALT)
        .child(logo_mark(64.0))
        .child(t_title("还没有默认客户端", 21.0).text_center())
        .child(
            t_body(
                "先扫描电脑上已有的 DDNet 客户端，或者重新打开引导下载一份官方最新版。",
                12.5,
            )
            .text_center(),
        )
        .child(
            btn_primary(text("扫描本机客户端"), move || {
                ctx_scan.start_scan();
                ctx_scan.go_to_page(Page::Clients);
            })
            .w_full()
            .h(px(46.0)),
        )
        .child(
            btn_secondary(text("打开首次引导"), move || {
                ctx_guide.update_launcher(|state| state.restart_onboarding());
                ctx_guide.locate_tab.set(super::state::LocateTab::Download);
                ctx_guide.phase.set(super::state::UiPhase::Onboarding);
                let target = ctx_guide.prepare_target.get_untracked();
                ctx_guide.request(BackendRequest::ProbeDisk { path: target });
            })
            .w_full()
            .h(px(44.0)),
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
        .min_w(px(0.0))
        .p(px(16.0))
        .gap(px(6.0))
        .child(t_dim(title, 11.5))
        .child(t_title(value, 22.0).text_color(TEXT))
        .child(t_dim(hint, 10.5).number_of_lines(1u32).truncate())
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
    view()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(t_section("快速操作"))
                .child(t_dim("常用入口", 11.0)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .w_full()
                .child(quick_card(
                    Icon::Search,
                    "扫描本机",
                    "扫描常见安装位置（Steam、Games、用户目录与已登记目录），不扫全盘。",
                    move || {
                        ctx_scan.start_scan();
                        ctx_scan.go_to_page(Page::Clients);
                    },
                ))
                .child(quick_card(
                    Icon::FolderPlus,
                    "添加客户端",
                    "选择或填写一个已有的 DDNet 客户端目录。",
                    move || ctx_add.open_add_dialog(),
                )),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .w_full()
                .child(quick_card(
                    Icon::Monitor,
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
                    Icon::Settings,
                    "打开设置",
                    "调整网络、更新源和启动行为。",
                    move || ctx_settings.go_to_page(Page::Settings),
                )),
        )
}

fn quick_card(
    kind: Icon,
    title: &'static str,
    description: &'static str,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .flex_1()
        .min_w(px(0.0))
        .p(px(14.0))
        .rounded_2xl()
        .bg(PANEL)
        .border_1()
        .border_color(BORDER)
        .window_drag(false)
        .on_press(on_press)
        .hover(|s| s.bg(PANEL_HOVER).border_color(BORDER_STRONG))
        .active(|s| s.scale(0.995))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(icon_tile(kind, 38.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    t_body(title, 12.5)
                        .text_color(TEXT)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(t_dim(description, 10.5).number_of_lines(2u32)),
        )
}

fn recent_installs(history: &[InstallHistoryRecord]) -> View {
    panel()
        .w_full()
        .p(px(18.0))
        .gap(px(10.0))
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
                .gap(px(6.0))
                .children(history.iter().take(4).map(|record| {
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .p(px(10.0))
                        .px(px(12.0))
                        .rounded_xl()
                        .bg(rgba(0xffffff06))
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    t_mono(format!("v{}", record.version), 12.0).text_color(TEXT),
                                )
                                .child(t_dim(record.client_id.clone(), 11.0).truncate())
                                .child(
                                    t_dim(
                                        record
                                            .completed_at
                                            .clone()
                                            .unwrap_or_else(|| "时间未知".to_string()),
                                        10.5,
                                    )
                                    .truncate(),
                                ),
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
