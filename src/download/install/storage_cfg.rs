//! 安装替换前保留用户自定义 `storage.cfg`。

use crate::error::ManagerError;
use std::fs;
use std::path::Path;

/// 替换前保留安装目录根部的用户自定义 `storage.cfg`。
///
/// 仅覆盖 replacement 目录中的 `storage.cfg`，不改变解压包携带的其他文件；
/// 旧安装不存在 `storage.cfg` 时保持 staged 原样。
pub(super) fn preserve_existing_storage_cfg(
    install_dir: &Path,
    replacement_dir: &Path,
) -> Result<(), ManagerError> {
    let existing = install_dir.join("storage.cfg");
    if !existing.is_file() {
        return Ok(());
    }
    fs::copy(&existing, replacement_dir.join("storage.cfg")).map_err(|error| {
        ManagerError::Internal(format!("failed to preserve install storage.cfg: {error}"))
    })?;
    Ok(())
}
