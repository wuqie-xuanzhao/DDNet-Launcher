//! 7z 安装包安全解压到 staging 目录。
//!
//! 使用 `sevenz-rust2` 的逐条目回调 API 与 `ExtractLimits` 自行校验路径、symlink、
//! 文件数与实际写入字节数，不依赖压缩包头部的声明大小，也不让 crate 直接整目录落盘。

use super::{ensure_inside_root, prepare_staging_dir, MAX_UNPACKED_BYTES, MAX_ZIP_FILES};
use crate::error::ManagerError;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

/// 将 7z 安装包安全解压到 staging 目录。
pub fn extract_7z_to_staging(package_path: &Path, staging_dir: &Path) -> Result<(), ManagerError> {
    extract_7z_to_staging_with_limits(package_path, staging_dir, MAX_ZIP_FILES, MAX_UNPACKED_BYTES)
}

/// 带可配置上限的 7z 解压入口，供生产路径与单元测试复用。
pub fn extract_7z_to_staging_with_limits(
    package_path: &Path,
    staging_dir: &Path,
    max_files: usize,
    max_bytes: u64,
) -> Result<(), ManagerError> {
    let reader = fs::File::open(package_path)
        .map_err(|error| ManagerError::Internal(format!("failed to open 7z file: {error}")))?;
    let staging_root = prepare_staging_dir(staging_dir)?;
    let result = extract_7z_archive(reader, &staging_root, max_files, max_bytes);
    if result.is_err() {
        // 失败时清理解压到一半的 staging，避免残留半成品客户端目录。
        let _ = fs::remove_dir_all(staging_dir);
    }
    result
}

/// 通过回调逐条目解压 7z；路径、symlink 与限额全部在写入前检查。
fn extract_7z_archive<R: Read + Seek>(
    reader: R,
    staging_root: &Path,
    max_files: usize,
    max_bytes: u64,
) -> Result<(), ManagerError> {
    let mut state = SevenZipExtractState {
        staging_root: staging_root.to_path_buf(),
        max_files,
        max_bytes,
        files: 0,
        bytes: 0,
        failure: None,
    };
    let limits = sevenz_rust2::ExtractLimits::new()
        .max_entries(max_files)
        .max_total_size(max_bytes);
    let decompress_result = sevenz_rust2::decompress_with_extract_fn_and_limits(
        reader,
        staging_root,
        limits,
        |entry, content, _dest| {
            if let Err(error) = extract_7z_entry(&mut state, entry, content) {
                state.failure = Some(error);
                return Err(sevenz_rust2::Error::Other(
                    "unsafe or invalid 7z entry".into(),
                ));
            }
            Ok(true)
        },
    );
    if let Some(error) = state.failure {
        return Err(error);
    }
    decompress_result
        .map_err(|error| ManagerError::Internal(format!("failed to extract 7z archive: {error}")))
}

struct SevenZipExtractState {
    staging_root: PathBuf,
    max_files: usize,
    max_bytes: u64,
    files: usize,
    bytes: u64,
    failure: Option<ManagerError>,
}

fn extract_7z_entry(
    state: &mut SevenZipExtractState,
    entry: &sevenz_rust2::ArchiveEntry,
    content: &mut dyn Read,
) -> Result<(), ManagerError> {
    state.files = state
        .files
        .checked_add(1)
        .ok_or_else(|| ManagerError::Internal("7z entry count overflow".to_string()))?;
    if state.files > state.max_files {
        return Err(ManagerError::Internal(format!(
            "7z contains more than {} files",
            state.max_files
        )));
    }
    if entry.is_anti_item() {
        return Err(ManagerError::Internal(format!(
            "unsafe 7z anti-item entry: {}",
            entry.name()
        )));
    }
    if is_sevenz_symlink(entry) {
        return Err(ManagerError::Internal(format!(
            "unsafe 7z symlink entry: {}",
            entry.name()
        )));
    }

    let relative_path = validate_sevenz_entry_path(entry.name())?;
    let output_path = state.staging_root.join(&relative_path);
    ensure_inside_root(&state.staging_root, &output_path)
        .map_err(|_| ManagerError::Internal(format!("unsafe 7z entry path: {}", entry.name())))?;

    if entry.is_directory() {
        fs::create_dir_all(&output_path).map_err(|error| {
            ManagerError::Internal(format!("failed to create 7z directory: {error}"))
        })?;
        return Ok(());
    }

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ManagerError::Internal(format!("failed to create 7z parent directory: {error}"))
        })?;
    }
    let mut output = fs::File::create(&output_path).map_err(|error| {
        ManagerError::Internal(format!("failed to create extracted 7z file: {error}"))
    })?;
    copy_7z_entry_bounded(content, &mut output, &mut state.bytes, state.max_bytes)
}

/// 校验 7z 条目路径并返回安全的相对路径。
fn validate_sevenz_entry_path(name: &str) -> Result<PathBuf, ManagerError> {
    if name.is_empty()
        || name.len() > 1024
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(ManagerError::Internal(format!(
            "unsafe 7z entry path: {name:?}"
        )));
    }
    // 目录条目可能带单个尾部 `/`，去掉后逐段校验。
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    if trimmed.is_empty() {
        return Err(ManagerError::Internal(format!(
            "unsafe 7z entry path: {name:?}"
        )));
    }
    let mut relative = PathBuf::new();
    for segment in trimmed.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.ends_with(['.', ' '])
            || segment
                .chars()
                .any(|ch| ch < ' ' || matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
            || is_windows_reserved_device_name(segment)
        {
            return Err(ManagerError::Internal(format!(
                "unsafe 7z entry path: {name:?}"
            )));
        }
        relative.push(segment);
    }
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(ManagerError::Internal(format!(
            "unsafe 7z entry path: {name:?}"
        )));
    }
    Ok(relative)
}

fn is_windows_reserved_device_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    stem.strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
}

/// 判断 7z 条目是否为 symlink/重解析点。
///
/// 7z 在 Windows 属性高 16 位保存 Unix mode，高 16 位文件类型为 `S_IFLNK`
/// 时按 symlink 拒绝；同时拒绝 Windows reparse point 属性。
fn is_sevenz_symlink(entry: &sevenz_rust2::ArchiveEntry) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const S_IFMT: u32 = 0o170000;
    const S_IFLNK: u32 = 0o120000;

    if !entry.has_windows_attributes {
        return false;
    }
    let attributes = entry.windows_attributes();
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || (attributes >> 16) & S_IFMT == S_IFLNK
}

fn copy_7z_entry_bounded(
    reader: &mut dyn Read,
    writer: &mut fs::File,
    total_bytes: &mut u64,
    max_bytes: u64,
) -> Result<(), ManagerError> {
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| ManagerError::Internal(format!("failed to read 7z entry: {error}")))?;
        if read == 0 {
            break;
        }
        let next_total = total_bytes
            .checked_add(read as u64)
            .ok_or_else(|| ManagerError::Internal("7z unpacked size overflow".to_string()))?;
        if next_total > max_bytes {
            return Err(ManagerError::Internal(format!(
                "7z unpacked size exceeds {max_bytes} bytes"
            )));
        }
        writer.write_all(&buffer[..read]).map_err(|error| {
            ManagerError::Internal(format!("failed to write extracted 7z entry: {error}"))
        })?;
        *total_bytes = next_total;
    }
    Ok(())
}
