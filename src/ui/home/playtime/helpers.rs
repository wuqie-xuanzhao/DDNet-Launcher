//! 游玩历史面板的日期、时长与徽章辅助函数。

use super::CELL_GAP;
use crate::models::playtime::{PlaytimeClientTotal, PlaytimeDay};
use crate::ui::icons::{icon, Icon};
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;
use time::{Date, Month, Weekday};

#[cfg(test)]
#[path = "../../../test/home_trend.rs"]
mod tests;

pub(super) fn month_summary(total_seconds: u64, played_days: usize) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.0))
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(t_title(format_hours_one_decimal(total_seconds), 25.0))
                .child(t_dim("小时", 11.5)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(t_title(played_days.to_string(), 25.0))
                .child(t_dim("天有游玩", 11.5)),
        )
}

pub(super) fn weekday_header() -> View {
    view()
        .flex()
        .flex_row()
        .gap(px(CELL_GAP))
        .w_full()
        .children(["一", "二", "三", "四", "五", "六", "日"].map(|label| {
            view()
                .flex()
                .flex_1()
                .justify_center()
                .child(t_dim(label, 10.5))
        }))
}

pub(super) fn heat_legend() -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(4.0))
        .w_full()
        .child(t_dim("少", 10.0))
        .child(legend_swatch(0))
        .child(legend_swatch(1))
        .child(legend_swatch(2))
        .child(legend_swatch(3))
        .child(legend_swatch(4))
        .child(t_dim("多", 10.0))
}

pub(super) fn legend_swatch(level: usize) -> View {
    view().size(px(10.0)).rounded(px(3.0)).bg(heat_color(level))
}

/// 周总时长相对前一周的变化百分比（四舍五入取整）。
pub(super) fn trend_delta_percent(week_total: u64, prev_total: u64) -> i64 {
    if prev_total == 0 {
        return 0;
    }
    ((week_total as f64 - prev_total as f64) / prev_total as f64 * 100.0).round() as i64
}

/// 判断所选周之前是否已有游玩记录。
pub(super) fn has_history_before(days: &[PlaytimeDay], week_begin: Date) -> bool {
    let week_key = date_key(week_begin);
    days.iter().any(|day| day.date.as_str() < week_key.as_str())
}

/// 游玩时长的周趋势胶囊：上升/下降箭头 + 带符号百分比。
pub(super) fn trend_badge(
    week_total: u64,
    prev_total: u64,
    is_current_week: bool,
    has_earlier: bool,
) -> View {
    let comparison = if is_current_week {
        "较上周"
    } else {
        "较前一周"
    };
    if week_total == 0 && prev_total == 0 {
        return trend_pill(
            None,
            "暂无记录",
            tone(MUTED, PANEL_ALT),
            format!("{comparison}暂无游玩记录"),
        );
    }
    if prev_total == 0 {
        if !has_earlier {
            let label = if is_current_week {
                "本周首次记录"
            } else {
                "当周首次记录"
            };
            return trend_pill(
                Some(Icon::TrendUp),
                label,
                tone(RED, RED_TINT),
                format!("{comparison}暂无数据，这是首次记录"),
            );
        }
        let label = if is_current_week {
            "上周无记录"
        } else {
            "前一周无记录"
        };
        return trend_pill(
            Some(Icon::TrendFlat),
            label,
            tone(MUTED, PANEL_ALT),
            format!("{comparison}没有记录，无法计算变化"),
        );
    }
    let change = trend_delta_percent(week_total, prev_total);
    let (kind, label, tone, description) = if change > 0 {
        (
            Icon::TrendUp,
            format!("+{change}%"),
            tone(RED, RED_TINT),
            format!("{comparison}上升 {change}%"),
        )
    } else if change < 0 {
        (
            Icon::TrendDown,
            format!("{change}%"),
            tone(GREEN, GREEN_TINT),
            format!("{comparison}下降 {}%", change.abs()),
        )
    } else {
        (
            Icon::TrendFlat,
            "0%".to_string(),
            tone(MUTED, PANEL_ALT),
            format!("{comparison}持平"),
        )
    };
    trend_pill(Some(kind), label, tone, description)
}

#[derive(Clone, Copy)]
struct TrendTone {
    fg: AdaptiveColor,
    bg: AdaptiveColor,
}

fn tone(fg: AdaptiveColor, bg: AdaptiveColor) -> TrendTone {
    TrendTone { fg, bg }
}

fn trend_pill(
    kind: Option<Icon>,
    label: impl IntoReactive<SharedString>,
    tone: TrendTone,
    tooltip: String,
) -> View {
    let TrendTone { fg, bg } = tone;
    let pill = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .h(px(26.0))
        .px(px(9.0))
        .rounded_full()
        .bg(bg);
    let pill = match kind {
        Some(kind) => pill.child(icon(kind, 14.0, fg)),
        None => pill,
    };
    pill.child(
        text(label)
            .font_family(FONT_BODY)
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg),
    )
    .tooltip(
        view()
            .px(px(9.0))
            .py(px(5.0))
            .rounded_lg()
            .bg(POPUP)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER_STRONG)
            .child(
                text(tooltip)
                    .font_family(FONT_BODY)
                    .text_size(px(11.5))
                    .text_color(TEXT),
            )
            .into_element(),
    )
}

pub(super) fn heat_level(seconds: u64) -> usize {
    if seconds == 0 {
        0
    } else if seconds < 30 * 60 {
        1
    } else if seconds < 2 * 3600 {
        2
    } else if seconds < 4 * 3600 {
        3
    } else {
        4
    }
}

pub(super) fn heat_color(level: usize) -> AdaptiveColor {
    match level {
        0 => TINT_06,
        1 => HEAT_1,
        2 => HEAT_2,
        3 => HEAT_3,
        _ => HEAT_4,
    }
}

pub(super) fn weekly_amount(seconds: u64) -> (String, &'static str) {
    if seconds == 0 {
        return ("0".to_string(), "小时");
    }
    if seconds >= 3600 {
        return (format!("{:.1}", seconds as f64 / 3600.0), "小时");
    }
    let minutes = ((seconds + 30) / 60).max(1);
    (minutes.to_string(), "分钟")
}

pub(super) fn format_hours_one_decimal(seconds: u64) -> String {
    format!("{:.1}", seconds as f64 / 3600.0)
}

/// 把秒数格式化为人类可读时长（例如 `13 小时 45 分钟`）。
pub(in crate::ui::home) fn format_duration_long(seconds: u64) -> String {
    if seconds == 0 {
        return "0 分钟".to_string();
    }
    if seconds < 60 {
        return format!("{seconds} 秒");
    }
    let total_minutes = seconds / 60;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours > 0 && minutes > 0 {
        format!("{hours} 小时 {minutes} 分钟")
    } else if hours > 0 {
        format!("{hours} 小时")
    } else {
        format!("{minutes} 分钟")
    }
}

pub(super) fn duration_phrase(seconds: u64) -> String {
    if seconds == 0 {
        "没有游玩记录".to_string()
    } else {
        format_duration_long(seconds)
    }
}

pub(super) fn client_label(client: &PlaytimeClientTotal) -> String {
    match client.version.as_deref() {
        Some(version) if !version.is_empty() => {
            format!("{} {}", client.client_name, version)
        }
        _ => client.client_name.clone(),
    }
}

pub(super) fn date_label(date: Date) -> String {
    format!("{}月{}日", u8::from(date.month()), date.day())
}

pub(super) fn weekday_cn(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "星期一",
        Weekday::Tuesday => "星期二",
        Weekday::Wednesday => "星期三",
        Weekday::Thursday => "星期四",
        Weekday::Friday => "星期五",
        Weekday::Saturday => "星期六",
        Weekday::Sunday => "星期日",
    }
}

pub(super) fn weekday_short(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "一",
        Weekday::Tuesday => "二",
        Weekday::Wednesday => "三",
        Weekday::Thursday => "四",
        Weekday::Friday => "五",
        Weekday::Saturday => "六",
        Weekday::Sunday => "日",
    }
}

pub(super) fn month_enum(month: u8) -> Month {
    Month::try_from(month).unwrap_or(Month::January)
}

pub(super) fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

pub(super) fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub(super) fn date_key(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

pub(super) fn month_key_from_date(date: Date) -> String {
    format!("{:04}-{:02}", date.year(), u8::from(date.month()))
}

pub(super) fn month_key_from_parts(year: i32, month: u8) -> String {
    format!("{year:04}-{month:02}")
}

pub(super) fn parse_month(key: &str) -> Option<(i32, u8)> {
    let mut parts = key.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

pub(super) fn parse_day(key: &str) -> Option<Date> {
    let mut parts = key.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = month_enum(parts.next()?.parse::<u8>().ok()?);
    let day = parts.next()?.parse::<u8>().ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

pub(super) fn week_start(date: Date) -> Date {
    days_before(date, date.weekday().number_days_from_monday() as u32)
}

pub(super) fn days_before(mut date: Date, count: u32) -> Date {
    for _ in 0..count {
        match date.previous_day() {
            Some(previous) => date = previous,
            None => break,
        }
    }
    date
}

pub(super) fn add_days(date: Date, count: u32) -> Date {
    let mut result = date;
    for _ in 0..count {
        match result.next_day() {
            Some(next) => result = next,
            None => break,
        }
    }
    result
}

pub(super) fn shift_month(ctx: &UiCtx, year: i32, month: u8, delta: i32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u8;
    let new_key = month_key_from_parts(new_year, new_month);
    let today = ctx.snapshot.get_untracked().playtime.today;
    let today_in_month = parse_day(&today).is_some_and(|date| month_key_from_date(date) == new_key);
    ctx.playtime_month.set(new_key.clone());
    ctx.playtime_selected_day.set(if today_in_month {
        today
    } else {
        format!("{new_key}-01")
    });
}

pub(super) fn select_day(ctx: &UiCtx, date: Date) {
    ctx.playtime_month.set(month_key_from_date(date));
    ctx.playtime_selected_day.set(date_key(date));
}
