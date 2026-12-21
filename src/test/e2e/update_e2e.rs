//! 更新检查端到端测试。
//!
//! 测试版本比较逻辑。

use crate::version::is_update_needed;

/// E2E：版本比较逻辑正确判断更新可用性。
#[test]
fn version_comparison_detects_updates() {
    // 新版本 → 需更新
    assert!(
        is_update_needed(Some("2.62.0"), "2.62.4"),
        "新版本应触发更新"
    );

    // 相同版本 → 无需更新
    assert!(
        !is_update_needed(Some("2.62.4"), "2.62.4"),
        "相同版本不应触发更新"
    );

    // 当前版本更高 → 无需更新
    assert!(
        !is_update_needed(Some("3.0.0"), "2.62.4"),
        "降级不应触发更新"
    );

    // nightly 版本比较
    assert!(
        is_update_needed(Some("1.2.3-rc.2"), "1.2.3-rc.10"),
        "rc.10 应大于 rc.2"
    );

    // 正式版 > nightly
    assert!(
        is_update_needed(Some("1.2.3-rc.10"), "1.2.3"),
        "正式版应大于 nightly"
    );
}
