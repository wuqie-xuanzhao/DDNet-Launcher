//! 启动客户端端到端测试。
//!
//! 测试进程检测和启动参数验证流程。

use crate::process::is_ddnet_process_name;

/// E2E：进程名识别逻辑。
#[test]
fn process_name_identification() {
    // 识别 DDNet 进程名
    assert!(is_ddnet_process_name("DDNet.exe"), "应识别 DDNet.exe");
    assert!(is_ddnet_process_name("ddnet.exe"), "应识别 ddnet.exe");
    assert!(is_ddnet_process_name("DDNet"), "应识别 DDNet");
    assert!(is_ddnet_process_name("ddnet"), "应识别 ddnet");

    // 拒绝非 DDNet 进程名
    assert!(!is_ddnet_process_name("other.exe"), "应拒绝非 DDNet 进程");
    assert!(!is_ddnet_process_name("DDNet_other.exe"), "应拒绝变体进程");
}

/// E2E：进程检测不阻塞。
#[test]
fn process_detection_is_fast() {
    let start = std::time::Instant::now();
    // 识别逻辑是纯字符串比较，应极快
    for _ in 0..1000 {
        let _ = is_ddnet_process_name("DDNet.exe");
    }
    let elapsed = start.elapsed();

    assert!(
        elapsed < std::time::Duration::from_millis(1),
        "1000 次进程名识别应在 1ms 内完成"
    );
}
