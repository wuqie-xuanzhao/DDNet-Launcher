//! 帧率采样器测试：恢复窗口后的长间隔重置与正常采样。

use super::FpsCounter;
use std::time::{Duration, Instant};

/// 从 `start` 起以 160Hz 输入 80 帧（500ms），返回最后一次采样结果。
fn feed_160_fps(counter: &mut FpsCounter, start: Instant) -> Option<f32> {
    let mut sample = None;
    for index in 1..=80 {
        let now = start + Duration::from_micros(6_250 * index);
        sample = counter.on_frame(now);
    }
    sample
}

#[test]
fn steady_160_fps_reports_near_160() {
    let start = Instant::now();
    let mut counter = FpsCounter::new(start);
    let Some(fps) = feed_160_fps(&mut counter, start) else {
        panic!("500ms 采样窗口应输出 FPS");
    };
    assert!((fps - 160.0).abs() < 1.0, "fps={fps}");
}

#[test]
fn hidden_gap_resets_instead_of_counting_pause_as_low_fps() {
    let start = Instant::now();
    let mut counter = FpsCounter::new(start);
    let timestamp = |index: u64| start + Duration::from_micros(6_250 * index);
    for index in 1..=80 {
        let _ = counter.on_frame(timestamp(index));
    }
    let last_before_hide = timestamp(80);
    let resume = last_before_hide + Duration::from_millis(600);
    assert!(
        counter.on_frame(resume).is_none(),
        "最小化/隐藏后的首帧只重置基准，不输出低 FPS"
    );
    let Some(fps) = feed_160_fps(&mut counter, resume) else {
        panic!("恢复后的 500ms 窗口应重新采样");
    };
    assert!((fps - 160.0).abs() < 1.0, "fps={fps}");
}
