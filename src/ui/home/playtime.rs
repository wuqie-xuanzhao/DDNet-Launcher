//! 启动台游玩历史：月历热力图、选中日详情与周洞察。

mod helpers;

use crate::models::playtime::{ActivePlaySession, PlaytimeDay, PlaytimeHistory};
use crate::ui::icons::{icon, Icon};
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use helpers::*;
use nsh_core::prelude::*;
use std::collections::HashMap;
use time::Date;

const CALENDAR_WIDTH: f32 = 300.0;
const CELL_HEIGHT: f32 = 28.0;
pub(super) const CELL_GAP: f32 = 4.0;
const BAR_AREA_HEIGHT: f32 = 78.0;

struct PlaytimeView<'a> {
    ctx: &'a UiCtx,
    history: &'a PlaytimeHistory,
    day_map: &'a HashMap<&'a str, &'a PlaytimeDay>,
    today_date: Date,
    today_key: String,
    selected_date: Date,
    selected_key: String,
}

/// 渲染首页游玩历史面板。
pub(super) fn playtime_panel(ctx: &UiCtx, history: &PlaytimeHistory) -> View {
    let Some(today_date) = parse_day(&history.today) else {
        let seen = ctx.snapshot_seen.with(|seen| *seen);
        let message = if seen {
            "暂时无法读取游玩记录。"
        } else {
            "正在读取游玩记录…"
        };
        return view()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .w_full()
            .p(px(16.0))
            .rounded_2xl()
            .bg(PANEL)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .child(t_section("游玩历史"))
            .child(t_dim(message, 11.5));
    };
    let day_map: HashMap<&str, &PlaytimeDay> = history
        .days
        .iter()
        .map(|day| (day.date.as_str(), day))
        .collect();
    let today_key = date_key(today_date);
    let today_month = month_key_from_date(today_date);
    let stored_month = ctx.playtime_month.get();
    let stored_selected = ctx.playtime_selected_day.get();
    let initial_month = if parse_month(&stored_month).is_some() {
        stored_month
    } else {
        today_month.clone()
    };
    let (year, month) =
        parse_month(&initial_month).unwrap_or((today_date.year(), u8::from(today_date.month())));
    let display_key = month_key_from_parts(year, month);
    let month_enum = month_enum(month);
    let first_day = Date::from_calendar_date(year, month_enum, 1).unwrap_or(today_date);
    let selected_date = parse_day(&stored_selected)
        .filter(|date| month_key_from_date(*date) == display_key)
        .or_else(|| (display_key == today_month).then_some(today_date))
        .unwrap_or(first_day);
    let view = PlaytimeView {
        ctx,
        history,
        day_map: &day_map,
        today_date,
        today_key,
        selected_date,
        selected_key: date_key(selected_date),
    };
    view.panel(year, month)
}

impl PlaytimeView<'_> {
    fn panel(&self, year: i32, month: u8) -> View {
        let display_key = month_key_from_parts(year, month);
        view()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(14.0))
            .w_full()
            .p(px(16.0))
            .rounded_2xl()
            .bg(PANEL)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .child(self.calendar_column(year, month, &display_key))
            .child(self.insights_column())
    }

    fn calendar_column(&self, year: i32, month: u8, display_key: &str) -> View {
        let month_total: u64 = self
            .history
            .days
            .iter()
            .filter(|day| day.date.get(0..7) == Some(display_key))
            .map(|day| day.total_seconds)
            .sum();
        let played_days = self
            .history
            .days
            .iter()
            .filter(|day| day.date.get(0..7) == Some(display_key) && day.total_seconds > 0)
            .count();
        let first_day =
            Date::from_calendar_date(year, month_enum(month), 1).unwrap_or(self.today_date);
        let leading = first_day.weekday().number_days_from_monday() as usize;
        let days = days_in_month(year, month) as usize;
        let total_cells = (leading + days).div_ceil(7) * 7;
        let mut rows: Vec<View> = Vec::new();
        let mut cells: Vec<View> = Vec::new();
        for index in 0..total_cells {
            if index >= leading && index < leading + days {
                let day = (index - leading + 1) as u8;
                let date =
                    Date::from_calendar_date(year, month_enum(month), day).unwrap_or(first_day);
                let key = date_key(date);
                let record = self.day_map.get(key.as_str()).copied();
                cells.push(self.day_cell(date, &key, record));
            } else {
                cells.push(view().flex_1().min_w(px(0.0)).h(px(CELL_HEIGHT)));
            }
            if cells.len() == 7 {
                rows.push(
                    view()
                        .flex()
                        .flex_row()
                        .gap(px(CELL_GAP))
                        .w_full()
                        .children(std::mem::take(&mut cells)),
                );
            }
        }
        view()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(CALENDAR_WIDTH))
            .gap(px(10.0))
            .child(self.month_header(year, month))
            .child(month_summary(month_total, played_days))
            .child(weekday_header())
            .child(
                view()
                    .flex()
                    .flex_col()
                    .gap(px(CELL_GAP))
                    .w_full()
                    .children(rows),
            )
            .child(heat_legend())
            .child(self.selected_detail())
    }

    fn month_header(&self, year: i32, month: u8) -> View {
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
                    .gap(px(8.0))
                    .child(icon(Icon::Calendar, 15.0, TEXT_SOFT))
                    .child(t_section(format!("{year}年{month}月"))),
            )
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(self.nav_button((year, month), -1, Icon::ChevronLeft))
                    .child(self.nav_button((year, month), 1, Icon::ChevronRight)),
            )
    }

    fn nav_button(&self, cursor: (i32, u8), delta: i32, kind: Icon) -> View {
        let (year, month) = cursor;
        let ctx = self.ctx.clone();
        let label = if delta < 0 {
            "上一个月"
        } else {
            "下一个月"
        };
        view()
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.0))
            .rounded_full()
            .bg(TINT_06)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .role(AccessibilityRole::Button)
            .label(label)
            .window_drag(false)
            .on_press(move || shift_month(&ctx, year, month, delta))
            .hover(|s| s.bg(PANEL_HOVER).border_color(BORDER_STRONG))
            .active(|s| s.scale(0.94))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
            .child(icon(kind, 14.0, TEXT_SOFT))
    }

    fn day_cell(&self, date: Date, key: &str, record: Option<&PlaytimeDay>) -> View {
        let seconds = record.map(|day| day.total_seconds).unwrap_or(0);
        let level = heat_level(seconds);
        let selected = key == self.selected_key;
        let is_today = key == self.today_key;
        let future = key > self.today_key.as_str();
        let text_color = if (selected && level > 0) || level >= 4 {
            INK
        } else if level == 0 {
            MUTED
        } else {
            TEXT
        };
        let background = if selected && level > 0 {
            ACCENT
        } else {
            heat_color(level)
        };
        let border_color = if selected {
            ACCENT
        } else if is_today {
            ACCENT_LINE
        } else {
            TRANSPARENT
        };
        let ctx = self.ctx.clone();
        let key_click = key.to_string();
        let label = format!("{}，{}", date_label(date), duration_phrase(seconds));
        let bright_hover = (selected && level > 0) || level >= 4;
        view()
            .flex()
            .items_center()
            .justify_center()
            .flex_1()
            .min_w(px(0.0))
            .h(px(CELL_HEIGHT))
            .rounded(px(9.0))
            .bg(background)
            .border(px(2.0))
            .border_color(border_color)
            .opacity(if future && seconds == 0 { 0.55 } else { 1.0 })
            .role(AccessibilityRole::Button)
            .label(label)
            .window_drag(false)
            .on_press(move || ctx.playtime_selected_day.set(key_click.clone()))
            .hover(move |s| {
                s.bg(if bright_hover {
                    ACCENT_HOVER
                } else {
                    PANEL_HOVER
                })
            })
            .active(|s| s.scale(0.94))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
            .child(
                text(date.day().to_string())
                    .font_family(FONT_BODY)
                    .text_size(px(11.5))
                    .font_weight(if selected || seconds > 0 {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(text_color),
            )
    }

    fn selected_detail(&self) -> View {
        let record = self.day_map.get(self.selected_key.as_str()).copied();
        let seconds = record.map(|day| day.total_seconds).unwrap_or(0);
        let active = self
            .history
            .active
            .as_ref()
            .filter(|_| self.selected_key == self.today_key);
        let title = format!(
            "{} {}",
            date_label(self.selected_date),
            weekday_cn(self.selected_date.weekday())
        );
        let mut card = view()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(3.0))
            .p(px(10.0))
            .rounded_xl()
            .bg(TINT_06)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .child(
                t_body(title, 12.5)
                    .text_color(TEXT)
                    .font_weight(FontWeight::SEMIBOLD),
            );
        let summary = if let Some(active) = active {
            format!(
                "正在游玩 {} · 今日累计 {}",
                active.client_name,
                format_duration_long(seconds)
            )
        } else if seconds == 0 {
            "这一天没有游玩记录。".to_string()
        } else {
            format!(
                "{} · {} 次启动",
                format_duration_long(seconds),
                record.map(|day| day.session_count).unwrap_or(0)
            )
        };
        card = card.child(t_dim(summary, 11.0).number_of_lines(1u32).truncate());
        if let Some(detail) = self.selected_detail_hint(record, active) {
            card = card.child(t_dim(detail, 10.5).number_of_lines(1u32).truncate());
        }
        card
    }

    fn selected_detail_hint(
        &self,
        record: Option<&PlaytimeDay>,
        active: Option<&ActivePlaySession>,
    ) -> Option<String> {
        if active.is_some() {
            return None;
        }
        if let Some(day) = record {
            if let Some(client) = day.clients.first() {
                if active.is_none() {
                    return Some(format!("主要：{}", client_label(client)));
                }
            }
        }
        if record.is_none() && self.history.days.is_empty() {
            return Some("通过启动台启动客户端后会自动计时。".to_string());
        }
        None
    }

    fn insights_column(&self) -> View {
        let week_begin = week_start(self.selected_date);
        let week: Vec<(Date, u64)> = (0..7)
            .map(|offset| {
                let date = add_days(week_begin, offset);
                (date, self.seconds_on(date))
            })
            .collect();
        let week_total: u64 = week.iter().map(|(_, seconds)| *seconds).sum();
        let prev_start = days_before(week_begin, 7);
        let prev_total: u64 = (0..7)
            .map(|offset| self.seconds_on(add_days(prev_start, offset)))
            .sum();
        let is_current_week = week_begin == week_start(self.today_date);
        let week_label = if is_current_week { "本周" } else { "当周" };
        let week_dates: Vec<Date> = week.iter().map(|(date, _)| *date).collect();
        let top_client = self.top_client_in_week(&week_dates);
        let streak = self.play_streak();
        let selected_seconds = self.seconds_on(self.selected_date);
        let max_seconds = week.iter().map(|(_, seconds)| *seconds).max().unwrap_or(0);
        let (amount, unit) = weekly_amount(week_total);
        let top_text = top_client
            .map(|client| format!("{week_label}常玩：{client}"))
            .unwrap_or_else(|| format!("{week_label}还没有游玩记录"));
        view()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(8.0))
            .child(self.insights_header(week_total, prev_total, is_current_week))
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(t_title(amount, 32.0))
                    .child(t_dim(unit, 12.0)),
            )
            .child(t_dim(
                format!("{week_label} · 当前连续游玩 {streak} 天"),
                11.5,
            ))
            .child(self.insights_top_client(top_text))
            .child(self.insights_selected_pill(selected_seconds))
            .child(self.insights_chart(&week, max_seconds))
            .child(t_dim("通过启动台启动客户端后自动计时。", 10.0))
    }

    fn insights_header(&self, week_total: u64, prev_total: u64, current: bool) -> View {
        view()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .gap_2()
            .child(t_section("游玩洞察"))
            .child(delta_badge(week_total, prev_total, current))
    }

    fn insights_top_client(&self, top_text: String) -> View {
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .w_full()
            .child(icon(Icon::Play, 12.0, MUTED))
            .child(t_dim(top_text, 11.0).number_of_lines(1u32).truncate())
    }

    fn insights_selected_pill(&self, selected_seconds: u64) -> View {
        view()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .w_full()
            .p(px(8.0))
            .rounded_xl()
            .bg(TINT_06)
            .child(
                t_dim(
                    format!(
                        "{} {} · {}",
                        date_label(self.selected_date),
                        weekday_cn(self.selected_date.weekday()),
                        format_duration_long(selected_seconds)
                    ),
                    10.5,
                )
                .number_of_lines(1u32)
                .truncate(),
            )
    }

    fn insights_chart(&self, week: &[(Date, u64)], max_seconds: u64) -> View {
        let bars: Vec<View> = week
            .iter()
            .map(|(date, seconds)| self.week_bar(*date, *seconds, max_seconds))
            .collect();
        view()
            .flex()
            .flex_row()
            .items_end()
            .gap(px(6.0))
            .w_full()
            .children(bars)
    }

    fn week_bar(&self, date: Date, seconds: u64, max_seconds: u64) -> View {
        let selected = date == self.selected_date;
        let height = if seconds == 0 || max_seconds == 0 {
            4.0
        } else {
            8.0 + (seconds as f32 / max_seconds as f32) * (BAR_AREA_HEIGHT - 8.0)
        };
        let bar_color = if seconds == 0 {
            TINT_14
        } else if selected {
            ACCENT
        } else {
            HEAT_3
        };
        let label_color = if selected { ACCENT } else { MUTED };
        let ctx = self.ctx.clone();
        view()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .flex_1()
            .min_w(px(0.0))
            .role(AccessibilityRole::Button)
            .label(format!(
                "选择 {}，{}",
                date_label(date),
                duration_phrase(seconds)
            ))
            .window_drag(false)
            .on_press(move || select_day(&ctx, date))
            .hover(|s| s.opacity(0.82))
            .active(|s| s.scale(0.96))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
            .child(
                view()
                    .flex()
                    .items_end()
                    .justify_center()
                    .w_full()
                    .h(px(BAR_AREA_HEIGHT))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(26.0))
                            .h(px(height))
                            .rounded_full()
                            .bg(bar_color),
                    ),
            )
            .child(
                text(weekday_short(date.weekday()))
                    .font_family(FONT_BODY)
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_size(px(10.5))
                    .text_color(label_color),
            )
    }

    fn seconds_on(&self, date: Date) -> u64 {
        let key = date_key(date);
        self.day_map
            .get(key.as_str())
            .map(|day| day.total_seconds)
            .unwrap_or(0)
    }

    fn top_client_in_week(&self, week: &[Date]) -> Option<String> {
        let mut totals: HashMap<(String, Option<String>), u64> = HashMap::new();
        for date in week {
            let key = date_key(*date);
            let Some(day) = self.day_map.get(key.as_str()) else {
                continue;
            };
            for client in &day.clients {
                *totals
                    .entry((client.client_name.clone(), client.version.clone()))
                    .or_default() += client.total_seconds;
            }
        }
        let mut best: Option<((String, Option<String>), u64)> = None;
        for entry in totals {
            if best.as_ref().is_none_or(|(_, seconds)| entry.1 > *seconds) {
                best = Some(entry);
            }
        }
        best.map(|((name, version), _)| match version {
            Some(version) if !version.is_empty() => format!("{name} {version}"),
            _ => name,
        })
    }

    fn play_streak(&self) -> u32 {
        let mut cursor = self.today_date;
        if self.seconds_on(cursor) == 0 {
            let Some(previous) = cursor.previous_day() else {
                return 0;
            };
            cursor = previous;
        }
        let mut streak: u32 = 0;
        while streak < 3650 && self.seconds_on(cursor) > 0 {
            streak += 1;
            let Some(previous) = cursor.previous_day() else {
                break;
            };
            cursor = previous;
        }
        streak
    }
}
