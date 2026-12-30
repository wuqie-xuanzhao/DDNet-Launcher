use super::{
    build_helper_args, build_setup_args, detect_install_mode, extract_portable_archive,
    parse_helper_args, select_launcher_asset, swap_portable_executable, validate_zip_entry_name,
    verify_update_asset_signature, AppUpdatePhase, AppUpdateState, LaunchInstallMode,
    LauncherAssetKind, LauncherUpdateAsset, UpdateTransaction,
};
use crate::error::ManagerError;
use crate::github_release::{GitHubReleaseAsset, GitHubReleaseResponse};
use std::fs;

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn release_with(assets: Vec<GitHubReleaseAsset>) -> GitHubReleaseResponse {
    GitHubReleaseResponse {
        tag_name: "v1.2.3".to_string(),
        html_url: "https://example.test/releases/v1.2.3".to_string(),
        body: Some("notes".to_string()),
        assets,
        prerelease: false,
        draft: false,
    }
}

fn assert_helper_sha_validation(args: &[String]) {
    let mut bad_sha = args.to_vec();
    let sha_index = bad_sha
        .iter()
        .position(|arg| arg == "--sha256")
        .expect("--sha256 存在");
    bad_sha[sha_index + 1] = "not-a-digest".to_string();
    assert!(parse_helper_args(&bad_sha).is_err());
    let mut missing_sha = args.to_vec();
    missing_sha.drain(sha_index..=sha_index + 1);
    assert!(parse_helper_args(&missing_sha).is_err());
}

fn asset(name: &str, digest: Option<&str>) -> GitHubReleaseAsset {
    GitHubReleaseAsset {
        name: name.to_string(),
        browser_download_url: format!("https://example.test/download/{name}"),
        size: 1234,
        digest: digest.map(str::to_string),
    }
}

fn sample_asset() -> LauncherUpdateAsset {
    LauncherUpdateAsset {
        name: "ddnet-launcher-1.2.3-windows-x64-portable.zip".to_string(),
        url: "https://example.test/download/portable.zip".to_string(),
        size: 100,
        sha256: DIGEST.to_string(),
        version: "1.2.3".to_string(),
        kind: LauncherAssetKind::PortableZip,
        release_url: Some("https://example.test/releases/v1.2.3".to_string()),
        release_notes: Some("notes".to_string()),
    }
}

fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).expect("zip 文件应创建成功");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, content) in entries {
        zip.start_file(*name, options).expect("zip entry 应写入");
        use std::io::Write;
        zip.write_all(content).expect("zip 内容应写入");
    }
    zip.finish().expect("zip 应完成");
}

fn helper_args(asset: &str, install: &str, restart: &str) -> Vec<String> {
    vec![
        "--apply-update".to_string(),
        "--parent-pid".to_string(),
        "4242".to_string(),
        "--kind".to_string(),
        "portable".to_string(),
        "--asset".to_string(),
        asset.to_string(),
        "--install-dir".to_string(),
        install.to_string(),
        "--restart-exe".to_string(),
        restart.to_string(),
        "--sha256".to_string(),
        DIGEST.to_string(),
    ]
}

#[test]
fn setup_args_include_all_users_only_for_machine_scope() {
    let dir = std::path::Path::new("C:/Program Files/DDNet Launcher");
    let per_user = super::build_setup_args(dir);
    assert!(!per_user.iter().any(|arg| arg == "/ALLUSERS"));
    let machine = super::build_setup_args_for_scope(dir, true);
    assert!(machine.iter().any(|arg| arg == "/ALLUSERS"));
    assert!(machine.iter().any(|arg| arg.contains("DDNet Launcher")));
}

#[test]
fn update_transaction_runs_full_happy_path_and_roundtrips() {
    let dir = tempfile::tempdir().expect("临时目录");
    let path = dir.path().join("update-state.json");
    let mut tx = UpdateTransaction::load_or_new(&path).expect("初始事务");
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);
    assert_eq!(tx.state().schema_version, 1);
    assert_eq!(tx.state().current_version, env!("CARGO_PKG_VERSION"));

    tx.begin_check().expect("check");
    assert_eq!(tx.state().phase, AppUpdatePhase::Checking);
    let plan = sample_asset();
    tx.mark_available(&plan).expect("available");
    assert_eq!(tx.state().phase, AppUpdatePhase::Available);
    assert_eq!(tx.state().target_version.as_deref(), Some("1.2.3"));
    assert_eq!(tx.state().asset_kind, Some(LauncherAssetKind::PortableZip));
    assert_eq!(tx.state().expected_sha256.as_deref(), Some(DIGEST));
    assert_eq!(tx.state().expected_size, Some(100));
    assert_eq!(
        tx.state().release_url.as_deref(),
        Some("https://example.test/releases/v1.2.3")
    );
    tx.begin_download().expect("download");
    tx.update_download_progress(40).expect("progress");
    assert_eq!(tx.state().downloaded_bytes, 40);
    tx.begin_verify().expect("verify");
    tx.mark_verified().expect("verified");
    assert_eq!(tx.state().phase, AppUpdatePhase::Ready);
    assert_eq!(tx.state().downloaded_bytes, 100);
    tx.begin_apply().expect("apply");
    tx.mark_restart_pending().expect("restart pending");
    assert_eq!(tx.state().phase, AppUpdatePhase::RestartPending);

    let reloaded = UpdateTransaction::load_or_new(&path).expect("重新加载");
    assert_eq!(reloaded.state(), tx.state());
    let json = fs::read_to_string(&path).expect("状态文件可读");
    assert!(json.contains("\"phase\": \"restart_pending\""));
    assert!(json.contains("\"schema_version\": 1"));
}

#[test]
fn update_transaction_rejects_invalid_transitions_without_state_change() {
    let dir = tempfile::tempdir().expect("临时目录");
    let path = dir.path().join("update-state.json");
    let mut tx = UpdateTransaction::load_or_new(&path).expect("初始事务");

    let error = tx.begin_download().expect_err("Idle 不能直接下载");
    assert!(matches!(error, ManagerError::Internal(_)));
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);
    assert!(!path.exists(), "非法转换不应触发写盘");

    assert!(matches!(tx.fail("nope"), Err(ManagerError::Internal(_))));
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);

    tx.begin_check().expect("check");
    assert!(matches!(tx.mark_verified(), Err(ManagerError::Internal(_))));
    assert_eq!(tx.state().phase, AppUpdatePhase::Checking);
}

#[test]
fn update_transaction_failure_path_can_retry_and_reset() {
    let dir = tempfile::tempdir().expect("临时目录");
    let path = dir.path().join("update-state.json");
    let mut tx = UpdateTransaction::load_or_new(&path).expect("初始事务");
    tx.begin_check().expect("check");
    tx.mark_available(&sample_asset()).expect("available");
    tx.begin_download().expect("download");
    tx.fail("download interrupted").expect("fail");
    assert_eq!(tx.state().phase, AppUpdatePhase::Failed);
    assert_eq!(tx.state().error.as_deref(), Some("download interrupted"));
    assert_eq!(tx.state().target_version.as_deref(), Some("1.2.3"));

    tx.begin_check().expect("重试 check 应允许");
    assert_eq!(tx.state().phase, AppUpdatePhase::Checking);
    assert!(tx.state().error.is_none());
    assert!(tx.state().target_version.is_none());

    tx.reset().expect("reset");
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);

    tx.begin_check().expect("check");
    tx.mark_available(&sample_asset()).expect("available");
    tx.begin_download().expect("download");
    tx.begin_verify().expect("verify");
    tx.mark_verified().expect("verified");
    tx.begin_apply().expect("apply");
    assert!(tx.reset().is_err(), "应用阶段禁止重置");
    tx.mark_restart_pending().expect("restart");
    assert!(tx.reset().is_err(), "重启待定阶段禁止重置");
    tx.mark_completed().expect("completed");
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);
    assert_eq!(tx.state().current_version, "1.2.3");
}

#[test]
fn update_transaction_persist_failure_keeps_memory_state() {
    let dir = tempfile::tempdir().expect("临时目录");
    let blocker = dir.path().join("not-a-dir");
    fs::write(&blocker, b"file").expect("创建阻塞文件");
    let path = blocker.join("update-state.json");

    let mut tx = UpdateTransaction::load_or_new(&path).expect("缺失文件按新状态加载");
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);
    let error = tx.begin_check().expect_err("写盘失败应返回错误");
    assert!(matches!(error, ManagerError::Internal(_)));
    assert_eq!(tx.state().phase, AppUpdatePhase::Idle);
    assert!(tx.state().updated_at.is_none());
}

#[test]
fn update_transaction_rejects_download_overflow() {
    let dir = tempfile::tempdir().expect("临时目录");
    let path = dir.path().join("update-state.json");
    let mut tx = UpdateTransaction::load_or_new(&path).expect("初始事务");
    tx.begin_check().expect("check");
    tx.mark_available(&sample_asset()).expect("available");
    tx.begin_download().expect("download");
    let error = tx.update_download_progress(101).expect_err("超出预期大小");
    assert!(matches!(error, ManagerError::Internal(_)));
    assert_eq!(tx.state().downloaded_bytes, 0);
}

#[test]
fn detects_install_mode_from_portable_marker() {
    assert_eq!(detect_install_mode(true), LaunchInstallMode::Portable);
    if cfg!(windows) {
        assert_eq!(detect_install_mode(false), LaunchInstallMode::Installer);
    } else {
        assert_eq!(detect_install_mode(false), LaunchInstallMode::Portable);
    }
}

#[test]
fn portable_asset_suffix_matches_supported_platform_architectures() {
    assert_eq!(
        super::portable::portable_asset_suffix_for_platform("windows", "x86_64"),
        Some("windows-x64-portable.zip".to_string())
    );
    assert_eq!(
        super::portable::portable_asset_suffix_for_platform("linux", "x86_64"),
        Some("linux-x64-portable.tar.xz".to_string())
    );
    assert_eq!(
        super::portable::portable_asset_suffix_for_platform("macos", "aarch64"),
        Some("macos-arm64-portable.tar.xz".to_string())
    );
    assert_eq!(
        super::portable::portable_asset_suffix_for_platform("linux", "riscv64"),
        None
    );
    assert_eq!(
        super::portable::portable_asset_suffix_for_platform("freebsd", "x86_64"),
        None
    );
}

#[test]
fn selects_portable_and_setup_assets_with_digest() {
    let suffix = super::portable::portable_asset_suffix_for_platform(
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .expect("当前平台应支持便携归档");
    let portable_name = format!("ddnet-launcher-1.2.3-{suffix}");
    let mut assets = vec![asset(
        "ddnet-launcher-1.2.3-windows-x64-setup.exe",
        Some("sha256:aaaa"),
    )];
    if cfg!(windows) {
        assets.push(asset(
            "ddnet-launcher-1.2.3-windows-x64-setup.exe",
            Some(&format!("sha256:{DIGEST}")),
        ));
    }
    assets.push(asset(&portable_name, Some(DIGEST)));
    assets.push(asset("other-portable.zip", Some(DIGEST)));
    let release = release_with(assets);

    let portable = select_launcher_asset(&release, LaunchInstallMode::Portable).expect("便携资产");
    assert_eq!(portable.name, portable_name);
    assert_eq!(portable.version, "1.2.3");
    assert_eq!(portable.sha256, DIGEST);
    assert_eq!(portable.kind, LauncherAssetKind::PortableZip);
    assert_eq!(portable.size, 1234);
    assert_eq!(
        portable.release_url.as_deref(),
        Some("https://example.test/releases/v1.2.3")
    );

    if cfg!(windows) {
        let setup =
            select_launcher_asset(&release, LaunchInstallMode::Installer).expect("安装资产");
        assert_eq!(setup.name, "ddnet-launcher-1.2.3-windows-x64-setup.exe");
        assert_eq!(setup.sha256, DIGEST);
        assert_eq!(setup.kind, LauncherAssetKind::SetupExe);
    } else {
        let error = select_launcher_asset(&release, LaunchInstallMode::Installer)
            .expect_err("非 Windows 不支持安装版自更新");
        assert!(matches!(error, ManagerError::NotFound(_)));
    }
}

#[test]
fn asset_selection_fails_on_missing_digest_or_no_match() {
    let suffix = super::portable::portable_asset_suffix_for_platform(
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .expect("当前平台应支持便携归档");
    let portable_name = format!("ddnet-launcher-1.2.3-{suffix}");
    let no_digest = release_with(vec![asset(&portable_name, None)]);
    let error = select_launcher_asset(&no_digest, LaunchInstallMode::Portable)
        .expect_err("缺 digest 应报错");
    assert!(matches!(error, ManagerError::Sha256Missing(_)));

    let invalid_digest = release_with(vec![asset(&portable_name, Some("sha256:not-hex"))]);
    let error = select_launcher_asset(&invalid_digest, LaunchInstallMode::Portable)
        .expect_err("无效 digest 应报错");
    assert!(matches!(error, ManagerError::Sha256Missing(_)));

    let only_other = release_with(vec![asset(
        "ddnet-launcher-1.2.3-freebsd-x64-portable.tar.xz",
        Some(DIGEST),
    )]);
    let error = select_launcher_asset(&only_other, LaunchInstallMode::Portable)
        .expect_err("无当前平台资产应报错");
    assert!(matches!(error, ManagerError::NotFound(_)));
}

#[test]
fn builds_setup_silent_args() {
    let args = build_setup_args(std::path::Path::new(r"C:\Games\DDNet Launcher"));
    assert_eq!(
        args,
        vec![
            "/VERYSILENT".to_string(),
            "/SUPPRESSMSGBOXES".to_string(),
            "/NORESTART".to_string(),
            "/NOICONS".to_string(),
            r"/DIR=C:\Games\DDNet Launcher".to_string(),
        ]
    );
}

#[test]
fn parses_helper_args_and_rejects_invalid_combinations() {
    assert!(parse_helper_args(&["--other".to_string()])
        .expect("无 apply 标志")
        .is_none());

    let dir = tempfile::tempdir().expect("临时目录");
    let asset = dir.path().join("ddnet-launcher.zip");
    let install = dir.path().join("install");
    let restart = install.join("ddnet-launcher.exe");
    let args = helper_args(
        &asset.to_string_lossy(),
        &install.to_string_lossy(),
        &restart.to_string_lossy(),
    );
    let request = parse_helper_args(&args)
        .expect("合法参数")
        .expect("应返回请求");
    assert_eq!(request.parent_pid, 4242);
    assert_eq!(request.kind, LauncherAssetKind::PortableZip);
    assert_eq!(request.asset, asset);
    assert_eq!(request.install_dir, install);
    assert_eq!(request.restart_exe, restart);

    let inline = vec![
        "--apply-update".to_string(),
        "--parent-pid=7".to_string(),
        "--kind=setup".to_string(),
        format!("--asset={}", asset.display()),
        format!("--install-dir={}", install.display()),
        format!("--restart-exe={}", restart.display()),
        format!("--sha256={DIGEST}"),
    ];
    assert_eq!(
        parse_helper_args(&inline)
            .expect("内联参数")
            .expect("请求")
            .kind,
        LauncherAssetKind::SetupExe
    );

    assert_eq!(request.expected_sha256.as_deref(), Some(DIGEST));
    assert_helper_sha_validation(&args);
}

#[test]
fn helper_args_roundtrip_state_file() {
    let dir = tempfile::tempdir().expect("临时目录");
    let asset = dir.path().join("installer.exe");
    let install = dir.path().join("install");
    let restart = install.join("ddnet-launcher.exe");
    let state_file = dir.path().join("update-state.json");
    let mut request = parse_helper_args(&helper_args(
        &asset.to_string_lossy(),
        &install.to_string_lossy(),
        &restart.to_string_lossy(),
    ))
    .expect("解析 helper 参数")
    .expect("存在请求");
    request.state_file = Some(state_file.clone());
    let rebuilt = build_helper_args(&request);
    let parsed = parse_helper_args(&rebuilt)
        .expect("重新解析 helper 参数")
        .expect("存在请求");
    assert_eq!(parsed, request);
    assert_eq!(parsed.state_file.as_deref(), Some(state_file.as_path()));
}

#[test]
fn signature_verification_rejects_unsigned_binary_on_windows() {
    let dir = tempfile::tempdir().expect("临时目录");
    let file = dir.path().join("ddnet-launcher.exe");
    fs::write(&file, b"not a signed executable").expect("写入测试文件");
    let result = verify_update_asset_signature(&file);
    #[cfg(windows)]
    assert!(result.is_err(), "未签名文件必须被识别为签名校验失败");
    #[cfg(not(windows))]
    assert!(result.is_ok());
}

#[test]
fn parses_helper_args_rejects_missing_and_invalid_values() {
    let dir = tempfile::tempdir().expect("临时目录");
    let asset = dir.path().join("ddnet-launcher.zip");
    let install = dir.path().join("install");
    let restart = install.join("ddnet-launcher.exe");
    let args = helper_args(
        &asset.to_string_lossy(),
        &install.to_string_lossy(),
        &restart.to_string_lossy(),
    );

    let mut missing_kind = args.clone();
    let kind_index = missing_kind
        .iter()
        .position(|arg| arg == "--kind")
        .expect("--kind 存在");
    missing_kind.drain(kind_index..=kind_index + 1);
    assert!(parse_helper_args(&missing_kind).is_err());

    let mut unknown = args.clone();
    unknown.push("--verbose".to_string());
    assert!(parse_helper_args(&unknown).is_err());

    let mut traversal = args.clone();
    let install_index = traversal
        .iter()
        .position(|arg| arg == "--install-dir")
        .expect("--install-dir 存在");
    traversal[install_index + 1] = "../evil".to_string();
    assert!(parse_helper_args(&traversal).is_err());

    let mut bad_pid = args;
    let pid_index = bad_pid
        .iter()
        .position(|arg| arg == "--parent-pid")
        .expect("pid");
    bad_pid[pid_index + 1] = "0".to_string();
    assert!(parse_helper_args(&bad_pid).is_err());
}

#[test]
fn extracts_safe_portable_zip_and_finds_launcher_exe() {
    let dir = tempfile::tempdir().expect("临时目录");
    let zip_path = dir.path().join("portable.zip");
    write_zip(
        &zip_path,
        &[
            ("ddnet-launcher.exe", b"new-exe"),
            ("data/keep.txt", b"data"),
        ],
    );
    let extract_root = dir.path().join("extract");
    let exe = extract_portable_archive(&zip_path, &extract_root).expect("安全 zip 应解压");
    assert_eq!(
        exe.file_name().and_then(|n| n.to_str()),
        Some("ddnet-launcher.exe")
    );
    assert_eq!(fs::read(&exe).expect("exe 可读"), b"new-exe");
    assert_eq!(
        fs::read(extract_root.join("data").join("keep.txt")).expect("data 可读"),
        b"data"
    );
}

#[test]
fn portable_zip_rejects_traversal_symlink_and_missing_exe() {
    let dir = tempfile::tempdir().expect("临时目录");

    let traversal_zip = dir.path().join("traversal.zip");
    write_zip(&traversal_zip, &[("../evil.txt", b"nope")]);
    let error = extract_portable_archive(&traversal_zip, &dir.path().join("out-traversal"))
        .expect_err("路径穿越应被拒绝");
    assert!(error.to_string().contains("unsafe zip entry path"));
    assert!(!dir.path().join("evil.txt").exists());

    let symlink_zip = dir.path().join("symlink.zip");
    let file = fs::File::create(&symlink_zip).expect("zip 文件");
    let mut zip = zip::ZipWriter::new(file);
    zip.add_symlink(
        "evil_link",
        "/etc/passwd",
        zip::write::SimpleFileOptions::default(),
    )
    .expect("symlink entry");
    zip.finish().expect("zip 完成");
    let error = extract_portable_archive(&symlink_zip, &dir.path().join("out-symlink"))
        .expect_err("symlink 应被拒绝");
    assert!(error.to_string().contains("symlink"));

    let missing_exe_zip = dir.path().join("no-exe.zip");
    write_zip(&missing_exe_zip, &[("readme.txt", b"hi")]);
    let error = extract_portable_archive(&missing_exe_zip, &dir.path().join("out-missing"))
        .expect_err("缺少启动器 exe 应报错");
    assert!(error.to_string().contains("ddnet-launcher.exe"));

    assert!(validate_zip_entry_name("a/../b").is_err());
    assert!(validate_zip_entry_name("a\\b").is_err());
    assert!(validate_zip_entry_name("C:/evil").is_err());
    assert!(validate_zip_entry_name("CON.txt").is_err());
    assert!(validate_zip_entry_name("data/keep.txt").is_ok());
}

#[test]
fn swaps_portable_executable_with_backup_and_rolls_back_on_bad_input() {
    let dir = tempfile::tempdir().expect("临时目录");
    let target = dir.path().join("ddnet-launcher.exe");
    let new_exe = dir.path().join("extract").join("ddnet-launcher.exe");
    fs::create_dir_all(new_exe.parent().expect("父目录")).expect("创建 extract");
    fs::write(&target, b"old-exe").expect("旧 exe");
    fs::write(&new_exe, b"new-exe").expect("新 exe");

    let old_path = swap_portable_executable(&new_exe, &target).expect("替换成功");
    assert_eq!(old_path, dir.path().join("ddnet-launcher.exe.old"));
    assert_eq!(fs::read(&target).expect("新 exe 可读"), b"new-exe");
    assert_eq!(fs::read(&old_path).expect("旧 exe 可读"), b"old-exe");
    assert!(!new_exe.exists());

    let missing_target = dir.path().join("missing").join("ddnet-launcher.exe");
    let error = swap_portable_executable(&target, &missing_target).expect_err("目标缺失应报错");
    assert!(matches!(error, ManagerError::Internal(_)));

    let missing_new = dir.path().join("no-such-new.exe");
    let target2 = dir.path().join("target2.exe");
    fs::write(&target2, b"old-2").expect("旧 exe 2");
    let error = swap_portable_executable(&missing_new, &target2).expect_err("新 exe 缺失应报错");
    assert!(matches!(error, ManagerError::Internal(_)));
    assert_eq!(fs::read(&target2).expect("旧 exe 保持"), b"old-2");
}

#[test]
fn state_default_matches_schema_contract() {
    let state = AppUpdateState::initial("0.1.0");
    assert_eq!(state.schema_version, 1);
    let json = serde_json::to_string(&state).expect("序列化");
    assert!(json.contains("\"phase\":\"idle\""));
    let roundtrip: AppUpdateState = serde_json::from_str(&json).expect("反序列化");
    assert_eq!(roundtrip, state);
}

#[test]
fn helper_args_accepts_paths_as_pathbuf_roundtrip() {
    let dir = tempfile::tempdir().expect("临时目录");
    let install = dir.path().join("install");
    let asset = dir.path().join("a.zip");
    let restart = install.join("ddnet-launcher.exe");
    let args = helper_args(
        &asset.to_string_lossy(),
        &install.to_string_lossy(),
        &restart.to_string_lossy(),
    );
    let request = parse_helper_args(&args).expect("合法").expect("Some");
    assert_eq!(request.asset, asset);
}
