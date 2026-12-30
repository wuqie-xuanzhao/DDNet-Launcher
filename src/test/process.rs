use std::fs;

#[test]
fn recognizes_ddnet_process_names() {
    assert!(super::is_ddnet_process_name("DDNet.exe"));
    assert!(super::is_ddnet_process_name("ddnet.exe"));
    assert!(super::is_ddnet_process_name("DDNet"));
    assert!(super::is_ddnet_process_name("ddnet"));
}

#[test]
fn rejects_non_ddnet_process_names() {
    assert!(!super::is_ddnet_process_name("notepad.exe"));
}

#[test]
fn resolve_launch_target_rejects_non_ddnet_file_name() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    fs::write(install_dir.join("notepad.exe"), b"").expect("测试文件应写入成功");

    let result = super::resolve_launch_target(&install_dir.join("notepad.exe"));

    assert!(result.is_err());
}

#[test]
fn resolve_launch_target_rejects_missing_file() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();

    let result = super::resolve_launch_target(&install_dir.join("DDNet.exe"));

    assert!(result.is_err());
}

#[test]
fn is_client_running_rejects_missing_file() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");

    let result = super::is_client_running(&temp_dir.path().join("DDNet.exe"));

    assert!(result.is_err());
}

#[test]
fn is_client_running_matches_current_test_process_path() {
    let current_exe = std::env::current_exe().expect("测试进程路径应可读取");

    let running = super::is_client_running(&current_exe).expect("当前进程应可检测");

    assert!(running);
}

#[test]
fn resolve_launch_target_rejects_incomplete_client_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    fs::write(install_dir.join("DDNet.exe"), b"").expect("测试可执行文件应写入成功");

    let result = super::resolve_launch_target(&install_dir.join("DDNet.exe"));

    assert!(result.is_err());
}

#[test]
fn resolve_launch_target_accepts_complete_client_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path();
    let executable_path = install_dir.join("DDNet.exe");
    fs::write(&executable_path, b"").expect("测试可执行文件应写入成功");
    fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let target = super::resolve_launch_target(&executable_path).expect("完整客户端应可解析");

    assert_eq!(target.executable_path, executable_path);
    assert_eq!(target.working_dir, install_dir);
}

#[test]
fn resolve_launch_target_accepts_teeworlds_directory() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = temp_dir.path().join("Teeworlds");
    fs::create_dir(&install_dir).expect("测试安装目录应创建成功");
    let executable_path = install_dir.join("teeworlds.exe");
    fs::write(&executable_path, b"").expect("测试可执行文件应写入成功");
    fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    fs::create_dir(install_dir.join("data")).expect("测试 data 目录应创建成功");

    let target = super::resolve_launch_target(&executable_path).expect("官方 Teeworlds 应可启动");

    assert_eq!(target.executable_path, executable_path);
    assert_eq!(target.working_dir, install_dir);
}

fn make_client_dir(temp_dir: &std::path::Path) -> std::path::PathBuf {
    let install_dir = temp_dir.join("DDNet");
    fs::create_dir_all(install_dir.join("data")).expect("测试 data 目录应创建成功");
    fs::write(install_dir.join("DDNet.exe"), b"fake-exe").expect("测试可执行文件应写入成功");
    fs::write(install_dir.join("storage.cfg"), b"").expect("测试 storage.cfg 应写入成功");
    install_dir
}

#[test]
fn resolve_launch_target_with_options_builds_args_env_and_script() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = make_client_dir(temp_dir.path());
    let script_dir = temp_dir.path().join("scripts");
    fs::create_dir_all(&script_dir).expect("创建脚本目录");
    let script_path = script_dir.join("session.cfg");
    fs::write(&script_path, b"player_name \"Temp\"\n").expect("写入临时脚本");
    let options = crate::models::LaunchOptions {
        arguments: vec!["connect".to_string(), "127.0.0.1:8303".to_string()],
        environment: vec![
            crate::models::LaunchEnvVar {
                key: "Z_VAR".to_string(),
                value: "z".to_string(),
            },
            crate::models::LaunchEnvVar {
                key: "A_VAR".to_string(),
                value: "a".to_string(),
            },
        ],
        working_dir: Some(temp_dir.path().to_string_lossy().to_string()),
        session_config_script: Some(script_path.to_string_lossy().to_string()),
        restore_snapshot_after_exit: false,
    };

    let target =
        super::resolve_launch_target_with_options(&install_dir.join("DDNet.exe"), &options)
            .expect("合法启动设置应可解析");

    assert_eq!(target.working_dir, temp_dir.path());
    assert_eq!(
        target.arguments,
        vec![
            "connect".to_string(),
            "127.0.0.1:8303".to_string(),
            "-f".to_string(),
            script_path.to_string_lossy().to_string(),
        ]
    );
    assert_eq!(target.environment[0].key, "A_VAR");
    assert_eq!(target.environment[1].key, "Z_VAR");

    let command = super::build_launch_command(&target);
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().to_string())
        .collect();
    assert_eq!(args, target.arguments);
    assert_eq!(
        command.get_current_dir(),
        Some(target.working_dir.as_path())
    );
}

#[test]
fn resolve_launch_target_with_options_rejects_invalid_configuration() {
    let temp_dir = tempfile::tempdir().expect("测试临时目录应创建成功");
    let install_dir = make_client_dir(temp_dir.path());
    let executable = install_dir.join("DDNet.exe");

    let duplicate_f = crate::models::LaunchOptions {
        arguments: vec!["-f".to_string()],
        ..Default::default()
    };
    assert!(super::resolve_launch_target_with_options(&executable, &duplicate_f).is_err());

    let missing_workdir = crate::models::LaunchOptions {
        working_dir: Some(
            temp_dir
                .path()
                .join("missing")
                .to_string_lossy()
                .to_string(),
        ),
        ..Default::default()
    };
    assert!(super::resolve_launch_target_with_options(&executable, &missing_workdir).is_err());

    let bad_env = crate::models::LaunchOptions {
        environment: vec![crate::models::LaunchEnvVar {
            key: "A=B".to_string(),
            value: "x".to_string(),
        }],
        ..Default::default()
    };
    assert!(super::resolve_launch_target_with_options(&executable, &bad_env).is_err());

    let bad_script = crate::models::LaunchOptions {
        session_config_script: Some(
            temp_dir
                .path()
                .join("session.txt")
                .to_string_lossy()
                .to_string(),
        ),
        ..Default::default()
    };
    assert!(super::resolve_launch_target_with_options(&executable, &bad_script).is_err());
}
