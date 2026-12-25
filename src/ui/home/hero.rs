//! 启动台主卡片：日期文案、客户端信息与启动操作。

use super::date::{date_heading, flavor_phrase, relative_time, timestamp_label, today_date};
use super::playtime::format_duration_long;
use crate::models::playtime::{ActivePlaySession, PlaytimeHistory};
use crate::models::{ClientHealth, ClientInstallation};
use crate::ui::backend_bridge::{AppSnapshot, BackendRequest};
use crate::ui::client_icon::client_icon;
use crate::ui::icons::{icon, Icon};
use crate::ui::state::{LocateTab, Page, UiCtx, UiPhase};
use crate::ui::theme::*;
use nsh_core::prelude::*;
use time::{Date, OffsetDateTime};

const AVATAR_SIZE: f32 = 80.0;
const ACTION_HEIGHT: f32 = 50.0;
const CARD_PADDING: f32 = 22.0;

#[derive(Clone, Copy)]
struct LaunchUi {
    launching: bool,
    running: bool,
}

struct PlayInfo {
    meta: String,
    journey: String,
}

fn local_now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// 渲染启动台左侧主卡片。
pub(super) fn hero_card(ctx: &UiCtx, snapshot: &AppSnapshot, launching: bool) -> View {
    match &snapshot.default_client {
        Some(client) => default_hero(ctx, snapshot, client, launching),
        None => {
            let now = local_now();
            let date = today_date(&snapshot.playtime.today, now);
            empty_hero(ctx, date, now, snapshot.clients.len())
        }
    }
}

/// 日期标题与跟随节日/时段的 DDNet 短句。
fn date_copy(date: Date, now: OffsetDateTime) -> View {
    let phrase = flavor_phrase(u8::from(date.month()), date.day(), now.hour());
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .child(
            t_body(date_heading(date), 13.0)
                .text_color(TEXT_SOFT)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(t_title(phrase, 22.0).number_of_lines(2u32))
}

fn default_hero(
    ctx: &UiCtx,
    snapshot: &AppSnapshot,
    client: &ClientInstallation,
    launching: bool,
) -> View {
    let now = local_now();
    let date = today_date(&snapshot.playtime.today, now);
    let healthy = client.health == ClientHealth::Ok;
    let can_launch = client.compatibility.can_launch;
    let active = active_for_client(&snapshot.playtime, client).is_some();
    let running = snapshot.default_running || active;
    let (status_label, status_color) = client_status(healthy, can_launch, active, running);
    let info = client_play_info(snapshot, client, now);
    panel()
        .h_full()
        .min_h(px(0.0))
        .p(px(CARD_PADDING))
        .justify_between()
        .child(date_copy(date, now))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .flex_1()
                .min_h(px(0.0))
                .py(px(8.0))
                .w_full()
                .child(hero_avatar())
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .flex_1()
                        .min_w(px(0.0))
                        .child(status_line(status_label, status_color))
                        .child(
                            t_title(client_title(client), 23.0)
                                .number_of_lines(1u32)
                                .truncate(),
                        )
                        .child(t_dim(info.meta, 11.0).number_of_lines(2u32))
                        .child(journey_line(info.journey)),
                ),
        )
        .child(bottom_actions(ctx, client, LaunchUi { launching, running }))
}

fn client_status(
    healthy: bool,
    can_launch: bool,
    active: bool,
    running: bool,
) -> (&'static str, AdaptiveColor) {
    if !healthy {
        ("目录不完整", RED)
    } else if !can_launch {
        ("兼容性受限", YELLOW)
    } else if active {
        ("正在游玩", GREEN)
    } else if running {
        ("运行中", GREEN)
    } else {
        ("主页实例", ACCENT)
    }
}

fn client_play_info(
    snapshot: &AppSnapshot,
    client: &ClientInstallation,
    now: OffsetDateTime,
) -> PlayInfo {
    let healthy = client.health == ClientHealth::Ok;
    let can_launch = client.compatibility.can_launch;
    let active = active_for_client(&snapshot.playtime, client);
    let (total_seconds, last_played_at) = client_playtime(&snapshot.playtime, client);
    let play_status = if let Some(active) = active {
        format!("已游玩 {}", format_duration_long(active.elapsed_seconds))
    } else if let Some(last) = last_played_at {
        format!("游玩于 {}", relative_time(last, now))
    } else {
        "尚未游玩".to_string()
    };
    let meta = format!(
        "{} · {} · 累计 {}",
        client.client_id,
        play_status,
        format_duration_long(total_seconds)
    );
    let journey = if !healthy {
        "请在客户端管理重新校验或重新添加。".to_string()
    } else if !can_launch {
        "当前平台可能无法启动此客户端。".to_string()
    } else if let Some(active) = active {
        format!("本次开始于 {}", timestamp_label(active.started_at, now))
    } else if snapshot.default_running {
        "检测到客户端正在运行。".to_string()
    } else if let Some(last) = last_played_at {
        format!("上次游玩：{}", timestamp_label(last, now))
    } else {
        "还没有游玩记录，启动一次试试。".to_string()
    };
    PlayInfo { meta, journey }
}

fn client_title(client: &ClientInstallation) -> String {
    match client
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty() && *version != client.display_name)
    {
        Some(version) => format!("{} {version}", client.display_name),
        None => client.display_name.clone(),
    }
}

fn hero_avatar() -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(AVATAR_SIZE))
        .flex_shrink_0()
        .rounded(px(24.0))
        .bg(ACCENT)
        .shadow_2xl()
        .shadow_color(ACCENT_TINT)
        .child(client_icon(64.0))
}

fn status_line(label: &'static str, color: AdaptiveColor) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .child(view().size(px(7.0)).rounded_full().bg(color))
        .child(t_dim(label, 11.0).text_color(TEXT_SOFT))
}

fn journey_line(text: String) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .mt(px(3.0))
        .child(icon(Icon::Gamepad, 13.0, MUTED))
        .child(t_dim(text, 10.5).number_of_lines(1u32).truncate())
}

fn active_for_client<'a>(
    history: &'a PlaytimeHistory,
    client: &ClientInstallation,
) -> Option<&'a ActivePlaySession> {
    history.active.as_ref().filter(|active| {
        active
            .client_installation_id
            .as_deref()
            .map_or(active.client_id == client.client_id, |id| id == client.id)
    })
}

fn client_playtime(history: &PlaytimeHistory, client: &ClientInstallation) -> (u64, Option<i64>) {
    let mut total_seconds = 0u64;
    let mut last_played_at: Option<i64> = None;
    for day in &history.days {
        for entry in &day.clients {
            let matches = entry
                .client_installation_id
                .as_deref()
                .map_or(entry.client_id == client.client_id, |id| id == client.id);
            if !matches {
                continue;
            }
            total_seconds = total_seconds.saturating_add(entry.total_seconds);
            if let Some(last) = entry.last_played_at {
                last_played_at = Some(last_played_at.map_or(last, |current| current.max(last)));
            }
        }
    }
    (total_seconds, last_played_at)
}

fn bottom_actions(ctx: &UiCtx, client: &ClientInstallation, launch: LaunchUi) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .child(launch_button(ctx, client, launch))
        .child(instance_switch_button(ctx, launch.launching))
}

fn launch_button(ctx: &UiCtx, client: &ClientInstallation, launch: LaunchUi) -> View {
    let healthy = client.health == ClientHealth::Ok;
    let can_launch = client.compatibility.can_launch;
    let enabled = !launch.launching && !launch.running && healthy && can_launch;
    let label = if launch.launching {
        "正在启动…"
    } else if launch.running {
        "游戏运行中"
    } else if !healthy {
        "目录不完整"
    } else if !can_launch {
        "暂不可启动"
    } else {
        "开始游戏"
    };
    let icon_color = if enabled { INK } else { MUTED };
    let button = view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .flex_1()
        .min_w(px(0.0))
        .h(px(ACTION_HEIGHT))
        .px(px(18.0))
        .rounded_full()
        .bg(if enabled { ACCENT } else { ACCENT_TINT })
        .role(AccessibilityRole::Button)
        .label(label)
        .window_drag(false)
        .child(icon(Icon::Play, 16.0, icon_color))
        .child(
            text(label)
                .font_family(FONT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.5))
                .text_color(if enabled { INK } else { MUTED }),
        );
    if !enabled {
        return button.disabled(true);
    }
    let ctx_launch = ctx.clone();
    button
        .on_press(move || {
            if ctx_launch.launching.get_untracked() {
                return;
            }
            ctx_launch.launching.set(true);
            ctx_launch.request(BackendRequest::LaunchDefaultClient);
        })
        .hover(|s| s.bg(ACCENT_HOVER))
        .active(|s| s.bg(ACCENT_HOVER).scale(0.985))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
}

fn instance_switch_button(ctx: &UiCtx, launching: bool) -> View {
    let enabled = !launching;
    let tooltip = if launching {
        "正在启动，暂时无法切换实例。".to_string()
    } else {
        "切换实例".to_string()
    };
    let button = view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(ACTION_HEIGHT))
        .px(px(14.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(if enabled { PANEL_ALT } else { TINT_0A })
        .border(px(BORDER_WIDTH))
        .border_color(if enabled { BORDER_STRONG } else { BORDER })
        .role(AccessibilityRole::Button)
        .label("切换实例")
        .window_drag(false)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(icon(Icon::Swap, 17.0, if enabled { TEXT } else { MUTED }))
        .child(
            text("切换实例")
                .font_family(FONT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.5))
                .text_color(if enabled { TEXT } else { MUTED }),
        )
        .tooltip(tooltip_box(tooltip));
    if !enabled {
        return button.disabled(true);
    }
    let ctx_switch = ctx.clone();
    button
        .on_press(move || ctx_switch.open_instance_picker())
        .hover(|s| s.bg(PANEL_HOVER))
        .active(|s| s.scale(0.95))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
}

fn tooltip_box(label: String) -> AnyElement {
    view()
        .px(px(9.0))
        .py(px(5.0))
        .rounded_lg()
        .bg(POPUP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .child(
            text(label)
                .font_family(FONT_BODY)
                .text_size(px(11.5))
                .text_color(TEXT),
        )
        .into_element()
}

fn empty_actions(ctx: &UiCtx, client_count: usize) -> View {
    let ctx_scan = ctx.clone();
    let ctx_guide = ctx.clone();
    let ctx_pick = ctx.clone();
    let ctx_clients = ctx.clone();
    if client_count > 0 {
        return view()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w_full()
            .child(
                btn_primary(text("选择主页实例"), move || {
                    ctx_pick.open_instance_picker();
                })
                .w_full()
                .h(px(46.0)),
            )
            .child(
                btn_secondary(text("客户端管理"), move || {
                    ctx_clients.go_to_page(Page::Clients);
                })
                .w_full()
                .h(px(44.0)),
            )
            .child(
                btn_secondary(text("扫描本机客户端"), move || {
                    ctx_scan.start_scan();
                    ctx_scan.go_to_page(Page::Clients);
                })
                .w_full()
                .h(px(44.0)),
            );
    }
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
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
                ctx_guide.locate_tab.set(LocateTab::Download);
                ctx_guide.phase.set(UiPhase::Onboarding);
                let target = ctx_guide.prepare_target.get_untracked();
                ctx_guide.request(BackendRequest::ProbeDisk { path: target });
            })
            .w_full()
            .h(px(44.0)),
        )
}

#[cfg(test)]
#[path = "../../test/home_hero.rs"]
mod tests;

fn empty_hero(ctx: &UiCtx, date: Date, now: OffsetDateTime, client_count: usize) -> View {
    let title = if client_count > 0 {
        "还没有主页实例".to_string()
    } else {
        "还没有默认客户端".to_string()
    };
    let description = if client_count > 0 {
        format!("已登记 {client_count} 个客户端实例，选择一个作为主页实例。")
    } else {
        "先扫描本机已有客户端，或重新打开引导下载官方最新版。".to_string()
    };
    panel()
        .h_full()
        .min_h(px(0.0))
        .p(px(CARD_PADDING))
        .gap(px(12.0))
        .justify_between()
        .child(date_copy(date, now))
        .child(
            view()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(10.0))
                .child(logo_mark(64.0))
                .child(t_title(title, 21.0).text_center())
                .child(
                    t_body(description, 12.0)
                        .text_center()
                        .number_of_lines(2u32),
                ),
        )
        .child(empty_actions(ctx, client_count))
}
