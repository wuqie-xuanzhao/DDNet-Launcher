use super::*;
use time::{Date, Month, OffsetDateTime, UtcOffset};

fn utc(date: Date, hour: u8, minute: u8) -> OffsetDateTime {
    date.with_hms(hour, minute, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
}

fn date(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
}

#[test]
fn date_heading_includes_weekday_and_holiday() {
    assert_eq!(date_heading(date(2026, 12, 25)), "12月25日 星期五 · 圣诞节");
    assert_eq!(date_heading(date(2026, 12, 23)), "12月23日 星期三");
}

#[test]
fn flavor_phrase_prefers_holiday_over_time_band() {
    assert_eq!(flavor_phrase(12, 25, 3), "圣诞快乐，钩钩命中。");
}

#[test]
fn holiday_table_maps_names_and_phrases() {
    assert_eq!(holiday_name(1, 1), Some("元旦"));
    assert_eq!(holiday_name(12, 25), Some("圣诞节"));
    assert_eq!(holiday_name(3, 10), None);
    assert_eq!(flavor_phrase(10, 1, 3), "国庆节快乐，去跑张图吧。");
    assert_eq!(flavor_phrase(2, 14, 3), "今天是情人节，去跑张图吧。");
}

#[test]
fn flavor_phrase_follows_time_of_day() {
    assert!(flavor_phrase(3, 10, 8).contains("清晨"));
    assert!(flavor_phrase(3, 10, 15).contains("午后"));
    assert!(flavor_phrase(3, 10, 20).contains("开黑"));
    assert!(flavor_phrase(3, 10, 23).contains("收工"));
}

#[test]
fn relative_time_uses_local_calendar_day() {
    let now = utc(date(2026, 12, 25), 12, 10);
    let label = |timestamp: i64| relative_time_with_offset(timestamp, now, &|_| UtcOffset::UTC);
    assert_eq!(label(now.unix_timestamp() - 30), "刚刚");
    assert_eq!(label(now.unix_timestamp() - 5 * 60), "5 分钟前");
    assert_eq!(label(now.unix_timestamp() - 2 * 3600), "2 小时前");
    let yesterday = date(2026, 12, 24)
        .with_hms(23, 0, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    assert_eq!(label(yesterday), "昨天");
    let two_days_ago = date(2026, 12, 23)
        .with_hms(23, 0, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    assert_eq!(label(two_days_ago), "2 天前");
}

#[test]
fn timestamp_label_marks_today_yesterday_and_older() {
    let now = utc(date(2026, 12, 25), 0, 30);
    let today = date(2026, 12, 25)
        .with_hms(0, 5, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    let yesterday = date(2026, 12, 24)
        .with_hms(21, 5, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    let older = date(2026, 12, 20)
        .with_hms(21, 5, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    let label = |timestamp: i64| timestamp_label_with_offset(timestamp, now, &|_| UtcOffset::UTC);
    assert_eq!(label(today), "今天 00:05");
    assert_eq!(label(yesterday), "昨天 21:05");
    assert_eq!(label(older), "12月20日 21:05");
}

#[test]
fn timestamp_label_uses_offset_at_timestamp() {
    let now = utc(date(2026, 12, 25), 0, 30);
    let timestamp = date(2026, 12, 24)
        .with_hms(21, 5, 0)
        .unwrap()
        .assume_offset(UtcOffset::UTC)
        .unix_timestamp();
    let east = UtcOffset::from_hms(8, 0, 0).unwrap();
    let label = timestamp_label_with_offset(timestamp, now, &|_| east);
    assert_eq!(label, "今天 05:05");
}

#[test]
fn invalid_today_key_falls_back_to_now() {
    let now = utc(date(2026, 12, 25), 0, 30);
    assert_eq!(today_date("", now), date(2026, 12, 25));
    assert_eq!(today_date("bad", now), date(2026, 12, 25));
}
