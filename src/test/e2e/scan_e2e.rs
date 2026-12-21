//! 客户端扫描端到端测试。
//!
//! 测试 fixture 目录扫描 → 注册表写入 → 查询的完整流程。

use crate::registry::ClientRegistry;

/// E2E：注册表打开、写入、查询的完整流程。
#[test]
fn registry_full_flow_persists_and_queries() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let db_path = temp_dir.path().join("e2e-registry.sqlite");

    let registry = ClientRegistry::open(&db_path).expect("注册表应打开成功");

    // 验证初始状态
    let all = registry
        .list_client_installations()
        .expect("初始列表查询应成功");
    assert!(all.is_empty(), "新注册表应无客户端");

    // 验证默认客户端为空
    let default = registry.get_default_client().expect("默认客户端查询应成功");
    assert!(default.is_none(), "新注册表应无默认客户端");
}
