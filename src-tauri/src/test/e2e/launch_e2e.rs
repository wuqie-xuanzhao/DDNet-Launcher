//! 启动客户端端到端测试。
//!
//! 测试进程检测和启动参数验证流程。

use crate::process::is_ddnet_process_name;

/// E2E：进程名识别逻辑。
#[test]
fn process_name_identification() {
    // 识别 DDNet 进程名（4 种规范形式）
    assert!(is_ddnet_process_name("DDNet.exe"), "应识别 DDNet.exe");
    assert!(is_ddnet_process_name("ddnet.exe"), "应识别 ddnet.exe");
    assert!(is_ddnet_process_name("DDNet"), "应识别 DDNet");
    assert!(is_ddnet_process_name("ddnet"), "应识别 ddnet");

    // 拒绝非 DDNet 进程名
    assert!(!is_ddnet_process_name("other.exe"), "应拒绝非 DDNet 进程");
    assert!(!is_ddnet_process_name("DDNet_other.exe"), "应拒绝变体进程");

    // 大小写敏感：仅接受 DDNet/ddnet 两档，不接受任意大小写组合
    assert!(
        !is_ddnet_process_name("DDNET.exe"),
        "应拒绝全大写扩展名形式"
    );
    assert!(!is_ddnet_process_name("Ddnet.exe"), "应拒绝混合大小写形式");
    assert!(!is_ddnet_process_name("DDNet.Exe"), "应拒绝大写扩展名");
    assert!(!is_ddnet_process_name("DDNET"), "应拒绝全大写无扩展名形式");

    // 精确匹配：拒绝路径、空白、空串和裸扩展名
    assert!(!is_ddnet_process_name(""), "应拒绝空串");
    assert!(!is_ddnet_process_name("   "), "应拒绝纯空白");
    assert!(!is_ddnet_process_name("DDNet.exe "), "应拒绝尾部空白");
    assert!(!is_ddnet_process_name(" DDNet.exe"), "应拒绝前导空白");
    assert!(
        !is_ddnet_process_name("C:\\DDNet.exe"),
        "应拒绝 Windows 路径形式"
    );
    assert!(
        !is_ddnet_process_name("/usr/bin/DDNet.exe"),
        "应拒绝 Unix 路径形式"
    );
    assert!(!is_ddnet_process_name(".exe"), "应拒绝裸扩展名");

    // 精确匹配：拒绝形似变体（防止误改为子串/前后缀匹配）
    assert!(!is_ddnet_process_name("MyDDNet.exe"), "应拒绝前缀变体");
    assert!(!is_ddnet_process_name("DDNetx.exe"), "应拒绝后缀变体");
    assert!(!is_ddnet_process_name("DDNet.exe.exe"), "应拒绝双扩展名");
    assert!(!is_ddnet_process_name("DDNet.com"), "应拒绝错误扩展名");
    assert!(
        !is_ddnet_process_name("DDNet-Client.exe"),
        "应拒绝连字符变体"
    );
}

/// E2E：进程检测不阻塞。
#[test]
fn process_detection_is_fast() {
    // 识别逻辑是纯字符串比较，应极快
    // 混用匹配与非匹配输入以同时覆盖 matches! 的命中与未命中两条分支
    let inputs = [
        "DDNet.exe",
        "ddnet.exe",
        "DDNet",
        "ddnet",
        "other.exe",
        "C:\\DDNet.exe",
        "MyDDNet.exe",
        "",
    ];
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        for name in inputs {
            let _ = is_ddnet_process_name(name);
        }
    }
    let elapsed = start.elapsed();

    assert!(
        elapsed < std::time::Duration::from_millis(10),
        "进程名识别（含匹配与未匹配分支）应在 10ms 内完成，实际: {elapsed:?}"
    );
}
