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
