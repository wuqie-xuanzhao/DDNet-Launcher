use super::*;

#[test]
fn backup_setup_install_dir_copies_tree_and_restores_rollback() {
    let temp = tempfile::tempdir().expect("临时目录");
    let install_dir = temp.path().join("QmClient");
    std::fs::create_dir_all(install_dir.join("data")).expect("创建安装目录");
    std::fs::write(install_dir.join("DDNet.exe"), b"old-exe").expect("写入旧 exe");
    std::fs::write(install_dir.join("storage.cfg"), b"old-storage").expect("写入旧配置");
    let rollback_dir = temp.path().join("QmClient.rollback");

    backup_setup_install_dir(&install_dir, &rollback_dir).expect("备份安装目录");
    assert_eq!(
        std::fs::read(rollback_dir.join("DDNet.exe")).expect("读取备份 exe"),
        b"old-exe"
    );
    assert_eq!(
        std::fs::read(rollback_dir.join("storage.cfg")).expect("读取备份配置"),
        b"old-storage"
    );

    std::fs::write(install_dir.join("DDNet.exe"), b"new-exe").expect("改写新 exe");
    crate::download::install::restore_rollback(&install_dir, &rollback_dir).expect("恢复回滚");
    assert_eq!(
        std::fs::read(install_dir.join("DDNet.exe")).expect("读取恢复后的 exe"),
        b"old-exe"
    );
    assert!(!rollback_dir.exists());
}

#[test]
fn backup_setup_install_dir_rejects_existing_rollback_dir() {
    let temp = tempfile::tempdir().expect("临时目录");
    let install_dir = temp.path().join("QmClient");
    std::fs::create_dir_all(&install_dir).expect("创建安装目录");
    let rollback_dir = temp.path().join("QmClient.rollback");
    std::fs::create_dir_all(&rollback_dir).expect("创建已有回滚目录");
    assert!(backup_setup_install_dir(&install_dir, &rollback_dir).is_err());
}
