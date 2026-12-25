use crate::models::{ClientInstallSource, ClientProfileMode, ClientUpdatePolicy};
use crate::service::Backend;
use std::path::{Path, PathBuf};

fn create_client_dir(root: &Path, exe_name: &str) -> PathBuf {
    std::fs::create_dir_all(root.join("data")).expect("data 目录应创建成功");
    std::fs::write(root.join(exe_name), b"MZ").expect("可执行文件应写入成功");
    std::fs::write(root.join("storage.cfg"), b"").expect("storage.cfg 应写入成功");
    root.to_path_buf()
}

#[test]
fn import_existing_ddnet_marks_shared_external_instance() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(&dir.path().join("Games").join("DDNet"), "DDNet.exe");

    let client = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect("已有 DDNet 目录应可导入");

    assert_eq!(client.client_id, "ddnet");
    assert_eq!(client.health, crate::models::ClientHealth::Ok);
    assert!(!client.manager_owned);
    assert_eq!(client.install_source, ClientInstallSource::Manual);
    assert_eq!(client.profile_mode, ClientProfileMode::Shared);
    assert_eq!(client.update_policy, ClientUpdatePolicy::External);
    assert_eq!(backend.list_clients().expect("读取记录").len(), 1);
}

#[test]
fn import_dropped_client_accepts_directory_and_known_executable() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(&dir.path().join("Games").join("DDNet"), "DDNet.exe");

    let from_dir = backend
        .import_dropped_client_path(&install_dir.to_string_lossy())
        .expect("拖入客户端目录应可导入");
    assert_eq!(from_dir.client_id, "ddnet");
    let exe_path = install_dir.join("DDNet.exe");
    let from_exe = backend
        .import_dropped_client_path(&exe_path.to_string_lossy())
        .expect("拖入已知可执行文件应按所在目录导入");
    assert_eq!(from_exe.id, from_dir.id);
    assert_eq!(backend.list_clients().expect("读取记录").len(), 1);
}

#[test]
fn import_dropped_client_rejects_archive_and_unknown_files() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");

    let archive = dir.path().join("DDNet.zip");
    std::fs::write(&archive, b"PK").expect("压缩包应写入成功");
    let archive_error = backend
        .import_dropped_client_path(&archive.to_string_lossy())
        .expect_err("压缩包不应自动导入");
    assert!(archive_error.to_string().contains("压缩包"));
    let tgz = dir.path().join("client.tgz");
    std::fs::write(&tgz, b"gz").expect("tgz 应写入成功");
    assert!(backend
        .import_dropped_client_path(&tgz.to_string_lossy())
        .expect_err("tgz 压缩包不应自动导入")
        .to_string()
        .contains("压缩包"));

    let setup = dir.path().join("QmClient-Setup.exe");
    std::fs::write(&setup, b"MZ").expect("安装器文件应写入成功");
    let setup_error = backend
        .import_dropped_client_path(&setup.to_string_lossy())
        .expect_err("安装器不应被当作客户端目录导入");
    assert!(setup_error.to_string().contains("安装器"));

    let unknown = dir.path().join("notes.txt");
    std::fs::write(&unknown, b"hello").expect("文本文件应写入成功");
    let unknown_error = backend
        .import_dropped_client_path(&unknown.to_string_lossy())
        .expect_err("未知文件不应被当作客户端可执行文件");
    assert!(unknown_error
        .to_string()
        .contains("不是已识别的客户端可执行文件"));

    let missing = dir.path().join("missing-dir");
    assert!(backend
        .import_dropped_client_path(&missing.to_string_lossy())
        .is_err());
}

#[test]
fn import_existing_teeworlds_detects_client_and_executable() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let install_dir =
        create_client_dir(&dir.path().join("Games").join("Teeworlds"), "teeworlds.exe");

    let client = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect("已有 Teeworlds 目录应可导入");

    assert_eq!(client.client_id, "teeworlds");
    assert_eq!(client.display_name, "Teeworlds");
    assert!(client.executable_path.ends_with("teeworlds.exe"));
    assert!(!client.manager_owned);
    assert_eq!(client.update_policy, ClientUpdatePolicy::External);
}

#[test]
fn import_existing_steam_client_keeps_steam_source() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(
        &dir.path()
            .join("Steam")
            .join("steamapps")
            .join("common")
            .join("ddnet"),
        "DDNet.exe",
    );

    let client = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect("Steam 客户端应可导入");

    assert_eq!(client.install_source, ClientInstallSource::Steam);
    assert!(!client.manager_owned);
    assert_eq!(client.update_policy, ClientUpdatePolicy::External);
    assert_eq!(client.profile_mode, ClientProfileMode::Shared);
}

#[test]
fn import_managed_instance_dir_recognizes_version_and_owner() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let backend = Backend::open(&data_root, &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(
        &data_root.join("instances").join("teeworlds").join("0.7.5"),
        "Teeworlds.exe",
    );

    let client = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect("受管实例应可导入");

    assert_eq!(client.client_id, "teeworlds");
    assert_eq!(client.version.as_deref(), Some("0.7.5"));
    assert!(client.manager_owned);
    assert_eq!(client.install_source, ClientInstallSource::Manager);
    assert_eq!(client.update_policy, ClientUpdatePolicy::Notify);
    assert_eq!(client.profile_mode, ClientProfileMode::Shared);
}

#[test]
fn import_rejects_inconsistent_managed_instance_directory() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let backend = Backend::open(&data_root, &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(
        &data_root.join("instances").join("teeworlds").join("0.7.5"),
        "DDNet.exe",
    );
    std::fs::write(install_dir.join("QmClient-Setup.ini"), b"")
        .expect("QmClient 目录特征文件应写入成功");
    std::fs::write(install_dir.join("QmClient-Updater.exe"), b"")
        .expect("QmClient 目录特征文件应写入成功");

    let error = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect_err("受管目录客户端不一致时应拒绝");
    assert!(error.to_string().contains("受管实例目录客户端不一致"));
}

#[test]
fn delete_managed_instance_removes_program_dir_and_keeps_config_data() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let backend = Backend::open(&data_root, &dir.path().join("cache")).expect("后端应打开");
    let install_dir = create_client_dir(
        &data_root.join("instances").join("ddnet").join("20.3.1"),
        "DDNet.exe",
    );
    let sentinel = data_root
        .join("config_profiles")
        .join("ddnet")
        .join("keep.cfg");
    std::fs::create_dir_all(sentinel.parent().expect("sentinel parent"))
        .expect("create profile dir");
    std::fs::write(&sentinel, b"keep").expect("write sentinel");

    let client = backend
        .import_existing_client_instance(&install_dir.to_string_lossy())
        .expect("受管实例应可导入");
    assert!(client.manager_owned);
    backend
        .delete_managed_client_instance(&client.id)
        .expect("删除受管实例应成功");

    assert!(!install_dir.exists());
    assert!(sentinel.is_file());
    assert!(backend.list_clients().expect("读取记录").is_empty());
}

#[test]
fn delete_managed_instance_rejects_default_and_external_instances() {
    let dir = tempfile::tempdir().expect("临时目录");
    let data_root = dir.path().join("data");
    let backend = Backend::open(&data_root, &dir.path().join("cache")).expect("后端应打开");
    let managed_dir = create_client_dir(
        &data_root.join("instances").join("ddnet").join("20.3.1"),
        "DDNet.exe",
    );
    let managed = backend
        .import_existing_client_instance(&managed_dir.to_string_lossy())
        .expect("受管实例应可导入");
    backend
        .set_default_client(&managed.id)
        .expect("设为默认应成功");
    let error = backend
        .delete_managed_client_instance(&managed.id)
        .expect_err("默认实例不得删除");
    assert!(error.to_string().contains("默认实例"));

    let external_dir = create_client_dir(&dir.path().join("Games").join("DDNet"), "DDNet.exe");
    let external = backend
        .import_existing_client_instance(&external_dir.to_string_lossy())
        .expect("外部实例应可导入");
    let error = backend
        .delete_managed_client_instance(&external.id)
        .expect_err("外部实例不得删除文件");
    assert!(error.to_string().contains("仅受管版本实例"));
    assert!(external_dir.is_dir());
}

#[test]
fn repeated_import_preserves_custom_name_default_and_identity() {
    let dir = tempfile::tempdir().expect("临时目录");
    let backend = Backend::open(dir.path(), &dir.path().join("cache")).expect("后端应打开");
    let install_dir =
        create_client_dir(&dir.path().join("Games").join("Teeworlds"), "Teeworlds.exe");
    let path = install_dir.to_string_lossy().to_string();

    let first = backend
        .import_existing_client_instance(&path)
        .expect("首次导入成功");
    backend
        .rename_client_installation(&first.id, "我的 Teeworlds")
        .expect("重命名成功");
    backend.set_default_client(&first.id).expect("设为默认成功");

    let second = backend
        .import_existing_client_instance(&path)
        .expect("重复导入成功");

    assert_eq!(second.id, first.id);
    assert_eq!(second.display_name, "我的 Teeworlds");
    assert!(second.is_default);
    assert_eq!(second.update_policy, ClientUpdatePolicy::External);
    assert_eq!(backend.list_clients().expect("读取记录").len(), 1);
}
