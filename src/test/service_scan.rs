use super::*;
use crate::models::{ClientCompatibility, ClientConfidence, ClientInstallSource};

#[test]
fn scan_cancel_state_cancel_returns_false_when_empty() {
    let state = ScanCancelState::default();
    assert!(!state.cancel());
}

#[test]
fn scan_cancel_state_cancel_returns_true_after_set() {
    let state = ScanCancelState::default();
    let token = CancellationToken::new();
    state.set(token);
    assert!(state.cancel());
    assert!(!state.cancel());
}

#[test]
fn collect_common_roots_does_not_panic() {
    let _ = collect_common_roots();
}

fn scan_hit_client(id: &str, health: ClientHealth, is_default: bool) -> ClientInstallation {
    ClientInstallation {
        id: id.to_string(),
        client_id: "qmclient".to_string(),
        display_name: "QmClient".to_string(),
        custom_name: None,
        install_dir: format!("C:/Games/{id}"),
        executable_path: format!("C:/Games/{id}/DDNet.exe"),
        storage_cfg_path: format!("C:/Games/{id}/storage.cfg"),
        data_dir: format!("C:/Games/{id}/data"),
        user_data_dir: None,
        version: None,
        is_default,
        health,
        missing_items: Vec::new(),
        install_source: ClientInstallSource::Manual,
        confidence: ClientConfidence::Compatible,
        manager_owned: false,
        compatibility: ClientCompatibility::default(),
        upstream_url: None,
        pe_company_name: None,
        pe_product_name: None,
        pe_file_version: None,
        exe_sha256: None,
        last_scanned_at: None,
    }
}

fn temp_registry() -> (tempfile::TempDir, ClientRegistry) {
    let dir = tempfile::tempdir().expect("临时目录");
    let registry =
        ClientRegistry::open(&dir.path().join("scan-test.sqlite")).expect("注册表应打开成功");
    (dir, registry)
}

#[test]
fn upsert_scan_hit_skips_unhealthy() {
    let (_dir, registry) = temp_registry();
    let broken = scan_hit_client("broken-1", ClientHealth::MissingExecutable, false);
    upsert_scan_hit(&registry, &broken, "priority");
    assert!(registry
        .list_client_installations()
        .expect("读取")
        .is_empty());
}

#[test]
fn upsert_scan_hit_preserves_existing_default() {
    let (_dir, registry) = temp_registry();
    let mut initial = scan_hit_client("preserved-1", ClientHealth::Ok, false);
    registry
        .upsert_client_installation(&initial)
        .expect("初始写入");
    registry
        .set_default_client("preserved-1")
        .expect("设置默认");
    initial.version = Some("1.2.3".to_string());
    upsert_scan_hit(&registry, &initial, "priority");
    let after = registry
        .client_installation_by_id("preserved-1")
        .expect("查询")
        .expect("存在");
    assert!(after.is_default);
    assert_eq!(after.version.as_deref(), Some("1.2.3"));
}

#[test]
fn upsert_scan_hit_preserves_user_custom_name() {
    let (_dir, registry) = temp_registry();
    let mut initial = scan_hit_client("custom-1", ClientHealth::Ok, false);
    initial.display_name = "我的客户端".to_string();
    initial.custom_name = Some("我的客户端".to_string());
    registry
        .upsert_client_installation(&initial)
        .expect("初始写入");
    let rescanned = scan_hit_client("custom-1", ClientHealth::Ok, false);
    upsert_scan_hit(&registry, &rescanned, "priority");
    let after = registry
        .client_installation_by_id("custom-1")
        .expect("查询")
        .expect("存在");
    assert_eq!(after.display_name, "我的客户端");
    assert_eq!(after.custom_name.as_deref(), Some("我的客户端"));
}

fn scan_walker_for_test<'a>(
    excluded: &'a [PathBuf],
    cancel: &'a CancellationToken,
    events: &'a EventBus,
) -> ScanWalker<'a> {
    ScanWalker {
        excluded,
        deadline: Instant::now() + Duration::from_secs(30),
        cancel,
        events,
        max_results: 50,
        candidates: Vec::new(),
    }
}

#[test]
fn scan_walker_keeps_candidates_when_deadline_expires() {
    let dir = tempfile::tempdir().expect("临时目录");
    let root = dir.path();
    std::fs::write(root.join("noise.txt"), b"").expect("写入噪声文件");
    let existing = root.join("client");
    let events = EventBus::new();
    let cancel = CancellationToken::new();
    let mut walker = scan_walker_for_test(&[], &cancel, &events);
    walker.candidates.push(existing.clone());
    walker.deadline = Instant::now() - Duration::from_secs(1);

    let stop = walker.walk_root(root);
    assert!(matches!(stop, WalkStop::TimedOut));
    assert_eq!(walker.candidates, vec![existing]);
}

#[test]
fn scan_walker_finds_executable_within_depth_limit() {
    let dir = tempfile::tempdir().expect("临时目录");
    let root = dir.path();
    let shallow = root.join("client");
    std::fs::create_dir_all(&shallow).expect("创建目录");
    std::fs::write(shallow.join("DDNet.exe"), b"").expect("写入 exe");

    let events = EventBus::new();
    let cancel = CancellationToken::new();
    let mut walker = scan_walker_for_test(&[], &cancel, &events);
    let stop = walker.walk_root(root);
    assert!(matches!(stop, WalkStop::Completed));
    assert_eq!(walker.candidates, vec![shallow]);
}

#[test]
fn scan_walker_ignores_executable_beyond_depth_limit() {
    let dir = tempfile::tempdir().expect("临时目录");
    let root = dir.path();
    let deep = root.join("a").join("b").join("c").join("d").join("e");
    std::fs::create_dir_all(&deep).expect("创建深层目录");
    std::fs::write(deep.join("DDNet.exe"), b"").expect("写入 exe");

    let events = EventBus::new();
    let cancel = CancellationToken::new();
    let mut walker = scan_walker_for_test(&[], &cancel, &events);
    let _ = walker.walk_root(root);
    assert!(walker.candidates.is_empty());
}

#[test]
fn scan_walker_prunes_excluded_subtree() {
    let dir = tempfile::tempdir().expect("临时目录");
    let root = dir.path();
    let skipped = root.join("Archive");
    std::fs::create_dir_all(&skipped).expect("创建目录");
    std::fs::write(skipped.join("DDNet.exe"), b"").expect("写入 exe");

    let events = EventBus::new();
    let cancel = CancellationToken::new();
    let excluded = vec![skipped.clone()];
    let mut walker = scan_walker_for_test(&excluded, &cancel, &events);
    let _ = walker.walk_root(root);
    assert!(walker.candidates.is_empty());
}
