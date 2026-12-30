//! 启动时清理上次崩溃或退出留下的临时产物。

use super::Backend;
use crate::download;
use crate::models::ClientInstallation;
use crate::registry::ClientRegistry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 执行启动清理：staging、过期下载缓存、prepare 残留与安装回滚残留。
pub(super) fn run_startup_cleanup(backend: &Backend) {
    if let Err(error) = download::install::cleanup_stale_staging(&backend.cache_dir.join("staging"))
    {
        log::error!("failed to cleanup stale staging: {error}");
    }
    cleanup_prepare_cache(&backend.cache_dir.join("prepare"));
    let downloads_dir = backend.cache_dir.join("downloads");
    if let Err(error) = download::cleanup_expired_cache_files(&downloads_dir, None) {
        log::error!("failed to cleanup expired download cache: {error}");
    }
    cleanup_stale_install_artifacts(&backend.registry);
}

/// 清理首次准备流程遗留的下载缓存文件；启动时不存在进行中的准备任务。
fn cleanup_prepare_cache(prepare_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(prepare_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// 按已注册客户端清理安装目录父级中的崩溃残留。
fn cleanup_stale_install_artifacts(registry: &ClientRegistry) {
    let installations = match registry.list_client_installations() {
        Ok(list) => list,
        Err(error) => {
            log::error!("failed to list client installations for cleanup: {error}");
            return;
        }
    };
    // 若上次安装/崩溃导致 install_dir 缺失但还留有回滚目录，先恢复再清理，避免误删唯一旧版本。
    for installation in &installations {
        let install_dir = Path::new(&installation.install_dir);
        if install_dir.exists() {
            continue;
        }
        if let Some(rollback) = download::install::list_rollback_dirs_for(install_dir).first() {
            if download::install::restore_rollback(install_dir, rollback).is_ok() {
                log::error!(
                    "restored missing client install from rollback: {}",
                    rollback.display()
                );
                // 恢复的是旧版本文件，需要重新校验并写回注册表，避免版本/可执行文件信息过期。
                match crate::client_scan::validate_client_dir(install_dir) {
                    Ok(mut restored) => {
                        restored.id = installation.id.clone();
                        restored.is_default = installation.is_default;
                        restored.manager_owned = installation.manager_owned;
                        restored.profile_mode = installation.profile_mode.clone();
                        restored.update_policy = installation.update_policy.clone();
                        restored.auto_update_policy = installation.auto_update_policy.clone();
                        restored.launch_options = installation.launch_options.clone();
                        if let Some(custom_name) = installation.custom_name.clone() {
                            restored.custom_name = Some(custom_name.clone());
                            restored.display_name = custom_name;
                        }
                        if installation.manager_owned {
                            restored.install_source = installation.install_source.clone();
                        }
                        if let Err(error) = registry.upsert_client_installation(&restored) {
                            log::error!(
                                "failed to refresh restored client {} in registry: {error}",
                                installation.id
                            );
                        }
                    }
                    Err(error) => {
                        log::error!(
                            "failed to revalidate restored client {}: {error}",
                            installation.id
                        );
                    }
                }
            }
        }
    }
    let protected_paths = collect_protected_rollback_paths(registry, &installations);
    let mut parent_dirs: HashSet<PathBuf> = HashSet::new();
    for installation in &installations {
        if let Some(parent) = Path::new(&installation.install_dir).parent() {
            parent_dirs.insert(parent.to_path_buf());
        }
    }
    for parent_dir in parent_dirs {
        if parent_dir.parent().is_none() {
            log::error!("skip cleanup for root parent dir: {}", parent_dir.display());
            continue;
        }
        if let Err(error) =
            download::install::cleanup_stale_install_artifacts(&parent_dir, &protected_paths)
        {
            log::error!(
                "failed to cleanup stale install artifacts at {}: {error}",
                parent_dir.display()
            );
        }
    }
}

/// 收集所有安装历史记录的回滚目录，避免启动清理误删仍可用于恢复的备份。
fn collect_protected_rollback_paths(
    registry: &ClientRegistry,
    installations: &[ClientInstallation],
) -> HashSet<PathBuf> {
    let mut protected = HashSet::new();
    for installation in installations {
        let Ok(history) = registry.list_install_history(&installation.id) else {
            continue;
        };
        for record in history {
            if let Some(path) = record.rollback_path {
                protected.insert(PathBuf::from(path));
            }
        }
    }
    protected
}
