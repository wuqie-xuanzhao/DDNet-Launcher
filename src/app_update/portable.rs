//! 启动器便携版自更新：安全解压、替换 exe 与失败回滚。

use super::helper::launch_restart_exe;
use super::{HelperRequest, MAX_PORTABLE_UNPACKED_BYTES};
use crate::error::ManagerError;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// 返回指定操作系统与架构对应的便携归档后缀；不支持的平台返回空。
pub(super) fn portable_asset_suffix_for_platform(os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    match os {
        "windows" => Some(format!("windows-{arch}-portable.zip")),
        "linux" | "macos" => Some(format!("{os}-{arch}-portable.tar.xz")),
        _ => None,
    }
}

pub(super) fn current_portable_asset_suffix() -> Option<String> {
    portable_asset_suffix_for_platform(std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn apply_portable_update(request: &HelperRequest) -> Result<(), ManagerError> {
    if !request.asset.is_file() {
        return Err(ManagerError::Internal(format!(
            "portable archive not found: {}",
            request.asset.display()
        )));
    }
    let install_parent = request
        .install_dir
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| {
            ManagerError::Internal(format!(
                "install dir has no parent: {}",
                request.install_dir.display()
            ))
        })?;
    let asset_name = request
        .asset
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| ManagerError::Internal("portable asset has no file name".to_string()))?;
    let extract_root = install_parent.join(format!(
        "{asset_name}.update-extract-{}",
        std::process::id()
    ));
    if extract_root.exists() {
        fs::remove_dir_all(&extract_root).map_err(|error| {
            ManagerError::Internal(format!(
                "failed to clear stale extract dir {}: {error}",
                extract_root.display()
            ))
        })?;
    }

    let outcome = (|| -> Result<(), ManagerError> {
        let new_exe = extract_portable_archive(&request.asset, &extract_root)?;
        #[cfg(windows)]
        super::verify_update_asset_signature(&new_exe)?;
        #[cfg(unix)]
        make_executable(&new_exe)?;
        let old_path = swap_portable_executable(&new_exe, &request.restart_exe)?;
        if let Err(error) = launch_restart_exe(&request.restart_exe, &request.install_dir) {
            return match rollback_portable_swap(&new_exe, &request.restart_exe, &old_path) {
                Ok(()) => Err(error),
                Err(rollback) => Err(ManagerError::Internal(format!(
                    "{error}; rollback failed: {rollback}"
                ))),
            };
        }
        let _ = fs::remove_file(&old_path);
        Ok(())
    })();

    outcome?;
    // 新版本已经激活并重启成功后，临时目录清理失败只记日志，不能把已完成的更新标记为失败。
    if let Err(error) = fs::remove_dir_all(&extract_root) {
        if error.kind() != std::io::ErrorKind::NotFound {
            eprintln!(
                "launcher updated but failed to remove extract dir {}: {error}",
                extract_root.display()
            );
        }
    }
    Ok(())
}

/// 解压便携包到 `extract_root`，返回找到的启动器可执行文件路径。
///
/// Windows 使用 `.zip`，Linux/macOS 使用 `.tar.xz`；两种格式都拒绝路径穿越、
/// 绝对路径、反斜杠路径、symlink/硬链接、保留设备名与解压总大小超限。
pub(crate) fn extract_portable_archive(
    asset: &Path,
    extract_root: &Path,
) -> Result<PathBuf, ManagerError> {
    let lower_name = asset
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if lower_name.ends_with(".tar.xz") {
        extract_portable_tar_xz(asset, extract_root)
    } else {
        extract_portable_zip(asset, extract_root)
    }
}

fn extract_portable_zip(asset: &Path, extract_root: &Path) -> Result<PathBuf, ManagerError> {
    let file = fs::File::open(asset).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to open portable archive {}: {error}",
            asset.display()
        ))
    })?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| ManagerError::Internal(format!("failed to read portable zip: {error}")))?;
    fs::create_dir_all(extract_root).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to create extract dir {}: {error}",
            extract_root.display()
        ))
    })?;

    let mut unpacked_bytes = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| {
            ManagerError::Internal(format!("failed to read zip entry: {error}"))
        })?;
        unpack_portable_entry(&mut entry, extract_root, &mut unpacked_bytes)?;
    }

    find_portable_launcher_exe(extract_root)
}

fn extract_portable_tar_xz(asset: &Path, extract_root: &Path) -> Result<PathBuf, ManagerError> {
    let file = fs::File::open(asset).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to open portable archive {}: {error}",
            asset.display()
        ))
    })?;
    let decoder = xz2::read::XzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    fs::create_dir_all(extract_root).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to create extract dir {}: {error}",
            extract_root.display()
        ))
    })?;
    let entries = archive.entries().map_err(|error| {
        ManagerError::Internal(format!("failed to read portable tar.xz: {error}"))
    })?;
    let mut unpacked_bytes = 0_u64;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            ManagerError::Internal(format!("failed to read tar entry: {error}"))
        })?;
        unpack_tar_entry(&mut entry, extract_root, &mut unpacked_bytes)?;
    }
    find_portable_launcher_exe(extract_root)
}

fn unpack_tar_entry<R: Read>(
    entry: &mut tar::Entry<'_, R>,
    extract_root: &Path,
    unpacked_bytes: &mut u64,
) -> Result<(), ManagerError> {
    let entry_path = entry
        .path()
        .map_err(|error| ManagerError::Internal(format!("failed to read tar entry path: {error}")))?
        .into_owned();
    validate_tar_entry_path(&entry_path)?;
    let entry_type = entry.header().entry_type();
    if entry_type.is_symlink() || entry_type.is_hard_link() {
        return Err(ManagerError::Internal(format!(
            "unsafe tar link entry: {}",
            entry_path.display()
        )));
    }
    let output_path = extract_root.join(&entry_path);
    if !output_path.starts_with(extract_root) {
        return Err(ManagerError::Internal(format!(
            "unsafe tar entry path: {}",
            entry_path.display()
        )));
    }
    if entry_type.is_dir() {
        fs::create_dir_all(&output_path).map_err(|error| {
            ManagerError::Internal(format!("failed to create tar directory: {error}"))
        })?;
        return Ok(());
    }
    if !entry_type.is_file() {
        return Err(ManagerError::Internal(format!(
            "unsupported tar entry type: {}",
            entry_path.display()
        )));
    }
    let remaining = MAX_PORTABLE_UNPACKED_BYTES.saturating_sub(*unpacked_bytes);
    if entry.header().size().unwrap_or(u64::MAX) > remaining {
        return Err(ManagerError::Internal(format!(
            "portable tar.xz unpacked size exceeds {MAX_PORTABLE_UNPACKED_BYTES} bytes"
        )));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create tar parent directory: {error}"))
        })?;
    }
    let mut output = fs::File::create(&output_path).map_err(|error| {
        ManagerError::Internal(format!("failed to create extracted file: {error}"))
    })?;
    #[cfg(unix)]
    let tar_mode = entry.header().mode().ok();
    let mut limited = entry.by_ref().take(remaining.saturating_add(1));
    let written = std::io::copy(&mut limited, &mut output)
        .map_err(|error| ManagerError::Internal(format!("failed to extract tar entry: {error}")))?;
    if written > remaining {
        return Err(ManagerError::Internal(format!(
            "portable tar.xz unpacked size exceeds {MAX_PORTABLE_UNPACKED_BYTES} bytes"
        )));
    }
    *unpacked_bytes = unpacked_bytes
        .checked_add(written)
        .ok_or_else(|| ManagerError::Internal("tar unpacked size overflow".to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = tar_mode.map(|mode| (mode & 0o777) | 0o600).unwrap_or(0o755);
        fs::set_permissions(&output_path, fs::Permissions::from_mode(mode)).map_err(|error| {
            ManagerError::Internal(format!("failed to set tar entry permissions: {error}"))
        })?;
    }
    Ok(())
}

fn validate_tar_entry_path(path: &Path) -> Result<(), ManagerError> {
    let text = path.to_string_lossy();
    if text.is_empty() || text.contains('\\') || text.contains('\0') {
        return Err(ManagerError::Internal(format!(
            "unsafe tar entry path: {text}"
        )));
    }
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let name = part.to_string_lossy();
                if is_windows_reserved_device_name(&name) {
                    return Err(ManagerError::Internal(format!(
                        "unsafe tar reserved device name: {text}"
                    )));
                }
            }
            _ => {
                return Err(ManagerError::Internal(format!(
                    "unsafe tar entry path: {text}"
                )));
            }
        }
    }
    Ok(())
}

type PortableZipEntry<'a> = zip::read::ZipFile<'a, fs::File>;

fn unpack_portable_entry(
    entry: &mut PortableZipEntry<'_>,
    extract_root: &Path,
    unpacked_bytes: &mut u64,
) -> Result<(), ManagerError> {
    let entry_name = entry
        .name()
        .map(|name| name.into_owned())
        .map_err(|error| {
            ManagerError::Internal(format!("failed to read zip entry name: {error}"))
        })?;
    validate_zip_entry_name(&entry_name)?;
    let is_symlink = entry
        .unix_mode()
        .is_some_and(|mode| (mode & 0o170000) == 0o120000);
    if is_symlink {
        return Err(ManagerError::Internal(format!(
            "unsafe zip symlink entry: {entry_name}"
        )));
    }
    let enclosed = entry
        .enclosed_name()
        .ok_or_else(|| ManagerError::Internal(format!("unsafe zip entry path: {entry_name}")))?;
    let output_path = extract_root.join(enclosed);
    if !output_path.starts_with(extract_root) {
        return Err(ManagerError::Internal(format!(
            "unsafe zip entry path: {entry_name}"
        )));
    }
    if entry.is_dir() {
        fs::create_dir_all(&output_path).map_err(|error| {
            ManagerError::Internal(format!("failed to create zip directory: {error}"))
        })?;
        return Ok(());
    }
    let remaining = MAX_PORTABLE_UNPACKED_BYTES.saturating_sub(*unpacked_bytes);
    if entry.size() > remaining {
        return Err(ManagerError::Internal(format!(
            "portable zip unpacked size exceeds {MAX_PORTABLE_UNPACKED_BYTES} bytes"
        )));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create zip parent directory: {error}"))
        })?;
    }
    let mut output = fs::File::create(&output_path).map_err(|error| {
        ManagerError::Internal(format!("failed to create zip extracted file: {error}"))
    })?;
    #[cfg(unix)]
    let zip_mode = entry.unix_mode();
    let mut limited = entry.by_ref().take(remaining.saturating_add(1));
    let written = std::io::copy(&mut limited, &mut output)
        .map_err(|error| ManagerError::Internal(format!("failed to extract zip entry: {error}")))?;
    if written > remaining {
        return Err(ManagerError::Internal(format!(
            "portable zip unpacked size exceeds {MAX_PORTABLE_UNPACKED_BYTES} bytes"
        )));
    }
    *unpacked_bytes = unpacked_bytes
        .checked_add(written)
        .ok_or_else(|| ManagerError::Internal("zip unpacked size overflow".to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = zip_mode.map(|mode| (mode & 0o777) | 0o600).unwrap_or(0o755);
        fs::set_permissions(&output_path, fs::Permissions::from_mode(mode)).map_err(|error| {
            ManagerError::Internal(format!("failed to set zip entry permissions: {error}"))
        })?;
    }
    Ok(())
}

pub(crate) fn validate_zip_entry_name(name: &str) -> Result<(), ManagerError> {
    if name.is_empty() || name.contains('\\') || name.contains('\0') {
        return Err(ManagerError::Internal(format!(
            "unsafe zip entry path: {name}"
        )));
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(ManagerError::Internal(format!(
            "unsafe zip entry path: {name}"
        )));
    }
    for component in name.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            if component == "." || component == ".." {
                return Err(ManagerError::Internal(format!(
                    "unsafe zip entry path: {name}"
                )));
            }
            continue;
        }
        if is_windows_reserved_device_name(component) {
            return Err(ManagerError::Internal(format!(
                "unsafe zip reserved device name: {name}"
            )));
        }
    }
    Ok(())
}

fn is_windows_reserved_device_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = stem.as_bytes();
    bytes.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && (b'1'..=b'9').contains(&bytes[3])
}

fn find_portable_launcher_exe(extract_root: &Path) -> Result<PathBuf, ManagerError> {
    for entry in walkdir::WalkDir::new(extract_root).max_depth(8) {
        let entry = entry.map_err(|error| {
            ManagerError::Internal(format!("failed to walk extracted archive: {error}"))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let is_launcher =
            file_name.eq_ignore_ascii_case("ddnet-launcher.exe") || file_name == "ddnet-launcher";
        if is_launcher {
            let path = entry.into_path();
            if !path.starts_with(extract_root) {
                return Err(ManagerError::Internal(
                    "extracted launcher exe escaped extract root".to_string(),
                ));
            }
            return Ok(path);
        }
    }
    Err(ManagerError::Internal(format!(
        "portable archive does not contain ddnet-launcher.exe or ddnet-launcher under {}",
        extract_root.display()
    )))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), ManagerError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to mark launcher executable {}: {error}",
            path.display()
        ))
    })
}

/// 将现有 exe 改名为 `.old`，再把新 exe 原子移动到位。
///
/// 任一步失败都会尽量恢复原 exe；成功返回 `.old` 备份路径。
pub(crate) fn swap_portable_executable(
    new_exe: &Path,
    target_exe: &Path,
) -> Result<PathBuf, ManagerError> {
    if !new_exe.is_file() {
        return Err(ManagerError::Internal(format!(
            "new launcher executable not found: {}",
            new_exe.display()
        )));
    }
    if !target_exe.is_file() {
        return Err(ManagerError::Internal(format!(
            "target launcher executable not found: {}",
            target_exe.display()
        )));
    }
    let old_path = with_appended_suffix(target_exe, ".old");
    if old_path.exists() {
        fs::remove_file(&old_path).map_err(|error| {
            ManagerError::Internal(format!(
                "failed to remove stale backup {}: {error}",
                old_path.display()
            ))
        })?;
    }
    fs::rename(target_exe, &old_path).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to move current executable {} to {}: {error}",
            target_exe.display(),
            old_path.display()
        ))
    })?;
    if let Err(error) = fs::rename(new_exe, target_exe) {
        let restore = fs::rename(&old_path, target_exe);
        let restore_note = match restore {
            Ok(()) => String::new(),
            Err(restore_error) => format!(
                "; additionally failed to restore backup {}: {restore_error}",
                old_path.display()
            ),
        };
        return Err(ManagerError::Internal(format!(
            "failed to move new executable into place: {error}{restore_note}"
        )));
    }
    Ok(old_path)
}

fn rollback_portable_swap(
    new_exe: &Path,
    target_exe: &Path,
    old_path: &Path,
) -> Result<(), ManagerError> {
    let _ = fs::remove_file(target_exe);
    fs::rename(old_path, target_exe).map_err(|error| {
        ManagerError::Internal(format!(
            "failed to restore previous executable {}: {error}",
            target_exe.display()
        ))
    })?;
    let _ = fs::remove_file(new_exe);
    Ok(())
}

fn with_appended_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value: OsString = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}
