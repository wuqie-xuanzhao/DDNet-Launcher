//! 启动时清理上次崩溃或退出留下的临时产物。

use super::Backend;
use crate::download;
use crate::models::{ClientInstallation, InstallHistoryStatus};
use crate::registry::ClientRegistry;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 执行启动清理：staging、过期下载缓存、安装回滚残留。
pub(super) fn run_startup_cleanup(backend: &Backend) {
    if let Err(error) = download::install::cleanup_stale_staging(&backend.cache_dir.join("staging"))
    {
        eprintln!("failed to cleanup stale staging: {error}");
    }
    let downloads_dir = backend.cache_dir.join("downloads");
    if let Err(error) = download::cleanup_expired_cache_files(&downloads_dir, None) {
        eprintln!("failed to cleanup expired download cache: {error}");
    }
    cleanup_stale_install_artifacts(&backend.registry);
}

/// 按已注册客户端清理安装目录父级中的崩溃残留。
fn cleanup_stale_install_artifacts(registry: &ClientRegistry) {
    let installations = match registry.list_client_installations() {
        Ok(list) => list,
        Err(error) => {
            eprintln!("failed to list client installations for cleanup: {error}");
            return;
        }
    };
    let protected_paths = collect_protected_rollback_paths(registry, &installations);
    let mut parent_dirs: HashSet<PathBuf> = HashSet::new();
    for installation in &installations {
        if let Some(parent) = Path::new(&installation.install_dir).parent() {
            parent_dirs.insert(parent.to_path_buf());
        }
    }
    for parent_dir in parent_dirs {
        if parent_dir.parent().is_none() {
            eprintln!("skip cleanup for root parent dir: {}", parent_dir.display());
            continue;
        }
        if let Err(error) =
            download::install::cleanup_stale_install_artifacts(&parent_dir, &protected_paths)
        {
            eprintln!(
                "failed to cleanup stale install artifacts at {}: {error}",
                parent_dir.display()
            );
        }
    }
}

/// 收集所有已完成安装记录的回滚目录，避免启动清理误删。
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
            if !matches!(record.status, InstallHistoryStatus::Completed) {
                continue;
            }
            if let Some(path) = record.rollback_path {
                protected.insert(PathBuf::from(path));
            }
        }
    }
    protected
}
