use super::*;

#[test]
fn trend_percent_rounds_to_whole_percent() {
    assert_eq!(trend_delta_percent(5_700, 6_000), -5);
    assert_eq!(trend_delta_percent(6_600, 6_000), 10);
    assert_eq!(trend_delta_percent(6_000, 6_000), 0);
}

#[test]
fn trend_percent_handles_empty_baseline() {
    assert_eq!(trend_delta_percent(0, 0), 0);
    assert_eq!(trend_delta_percent(3_600, 0), 0);
    assert_eq!(trend_delta_percent(0, 3_600), -100);
}

#[test]
fn history_before_week_checks_earlier_days_only() {
    use crate::models::playtime::PlaytimeDay;
    use time::Month;

    let week_begin = Date::from_calendar_date(2026, Month::December, 21).unwrap();
    let day = |date: &str| PlaytimeDay {
        date: date.to_string(),
        ..PlaytimeDay::default()
    };
    assert!(!has_history_before(&[], week_begin));
    assert!(!has_history_before(
        &[day("2026-12-21"), day("2026-12-25")],
        week_begin
    ));
    assert!(has_history_before(
        &[day("2026-12-14"), day("2026-12-21")],
        week_begin
    ));
}
