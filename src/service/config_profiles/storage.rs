//! 配置方案文件读写、摘要校验、原子替换与导入导出。

use super::common::{file_category, max_file_bytes, validate_relative_path};
use super::{BackupMeta, MAX_PROFILE_FILES};
use crate::error::ManagerError;
use crate::models::{ConfigProfile, ConfigProfileFile};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub(super) fn validate_client_id(client_id: &str) -> Result<(), ManagerError> {
    if is_supported_client(client_id) {
        Ok(())
    } else {
        Err(ManagerError::Internal(format!(
            "当前配置方案仅支持 DDNet / Teeworlds / QmClient，不支持的客户端：{client_id}"
        )))
    }
}

pub(super) fn is_supported_client(client_id: &str) -> bool {
    matches!(client_id, "ddnet" | "teeworlds" | "qmclient")
}

pub(super) fn validate_token(value: &str, label: &str) -> Result<(), ManagerError> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(ManagerError::Internal(format!("{label}非法：{value}")));
    }
    Ok(())
}

pub(super) fn read_profile_files(
    profile_dir: &Path,
    client_id: &str,
    file_entries: &[ConfigProfileFile],
) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    let files_dir = profile_dir.join("files");
    if !files_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in WalkDir::new(&files_dir).follow_links(false).max_depth(16) {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取配置方案文件失败：{error}")))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(&files_dir)
            .map_err(|_| ManagerError::Internal("读取配置方案相对路径失败。".to_string()))?;
        let Some(relative) = relative.to_str() else {
            return Err(ManagerError::Internal(
                "配置方案包含非 UTF-8 文件名，拒绝读取。".to_string(),
            ));
        };
        let path = relative.replace('\\', "/");
        validate_profile_path(client_id, &path)?;
        if files.len() >= MAX_PROFILE_FILES {
            return Err(ManagerError::Internal(format!(
                "配置方案文件数量超过上限（{MAX_PROFILE_FILES} 个）。"
            )));
        }
        let limit = max_file_bytes(client_id, &path);
        let meta = fs::symlink_metadata(entry.path()).map_err(|error| {
            ManagerError::Internal(format!("读取方案文件信息失败 {path}：{error}"))
        })?;
        if !meta.file_type().is_file() {
            continue;
        }
        if meta.len() > limit {
            return Err(ManagerError::Internal(format!(
                "配置方案文件 {path} 超过大小上限。"
            )));
        }
        let bytes = fs::read(entry.path()).map_err(|error| {
            ManagerError::Internal(format!("读取方案文件 {path} 失败：{error}"))
        })?;
        if bytes.len() as u64 > limit {
            return Err(ManagerError::Internal(format!(
                "配置方案文件 {path} 超过大小上限。"
            )));
        }
        files.push((path, bytes));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    if !file_entries.is_empty() {
        verify_file_entries(client_id, &files, file_entries)?;
    }
    Ok(files)
}

pub(super) fn validate_profile_path(client_id: &str, path: &str) -> Result<(), ManagerError> {
    validate_relative_path(path)?;
    if file_category(client_id, path).is_some() {
        Ok(())
    } else {
        Err(ManagerError::Internal(format!(
            "配置方案路径不在客户端白名单内：{path}"
        )))
    }
}

pub(super) fn validate_profile_manifest(profile: &ConfigProfile) -> Result<(), ManagerError> {
    validate_client_id(&profile.client_id)?;
    for path in &profile.files {
        validate_profile_path(&profile.client_id, path)?;
    }
    for entry in &profile.file_entries {
        validate_profile_path(&profile.client_id, &entry.path)?;
        if !is_sha256_hex(&entry.sha256) {
            return Err(ManagerError::Internal(format!(
                "配置方案文件摘要格式非法：{}",
                entry.path
            )));
        }
    }
    if profile.schema_version >= 2
        && (profile.file_entries.len() != profile.files.len()
            || profile
                .files
                .iter()
                .any(|path| !profile.file_entries.iter().any(|entry| &entry.path == path)))
    {
        return Err(ManagerError::Internal(
            "v2 配置方案缺少完整的文件摘要清单。".to_string(),
        ));
    }
    Ok(())
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn build_file_entries(
    client_id: &str,
    files: &[(String, Vec<u8>)],
) -> Result<Vec<ConfigProfileFile>, ManagerError> {
    let mut entries = Vec::with_capacity(files.len());
    for (path, bytes) in files {
        validate_profile_path(client_id, path)?;
        let category = file_category(client_id, path).ok_or_else(|| {
            ManagerError::Internal(format!("配置方案路径不在客户端白名单内：{path}"))
        })?;
        entries.push(ConfigProfileFile {
            path: path.clone(),
            size: bytes.len() as u64,
            sha256: crate::download::verify::sha256_hex(bytes),
            category,
        });
    }
    Ok(entries)
}

pub(super) fn verify_file_entries(
    client_id: &str,
    files: &[(String, Vec<u8>)],
    file_entries: &[ConfigProfileFile],
) -> Result<(), ManagerError> {
    let by_path: BTreeMap<&str, &[u8]> = files
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    let mut listed = BTreeSet::new();
    for entry in file_entries {
        validate_profile_path(client_id, &entry.path)?;
        if !listed.insert(entry.path.as_str()) {
            return Err(ManagerError::Internal(format!(
                "配置方案文件清单包含重复路径：{}",
                entry.path
            )));
        }
        let Some(bytes) = by_path.get(entry.path.as_str()) else {
            return Err(ManagerError::Internal(format!(
                "配置方案文件缺失或摘要校验失败：{}",
                entry.path
            )));
        };
        let actual_size = bytes.len() as u64;
        if actual_size != entry.size {
            return Err(ManagerError::Internal(format!(
                "配置方案文件大小校验失败：{}（清单 {} 字节，实际 {} 字节）",
                entry.path, entry.size, actual_size
            )));
        }
        let actual_sha256 = crate::download::verify::sha256_hex(bytes);
        if !actual_sha256.eq_ignore_ascii_case(&entry.sha256) {
            return Err(ManagerError::Internal(format!(
                "配置方案文件摘要校验失败：{}（清单 {}，实际 {}）",
                entry.path, entry.sha256, actual_sha256
            )));
        }
        if file_category(client_id, &entry.path) != Some(entry.category) {
            return Err(ManagerError::Internal(format!(
                "配置方案文件分类不正确：{}",
                entry.path
            )));
        }
    }
    if by_path.len() != file_entries.len() {
        let extra: Vec<&str> = by_path
            .keys()
            .filter(|path| !listed.contains(**path))
            .copied()
            .collect();
        return Err(ManagerError::Internal(format!(
            "配置方案目录包含清单外文件：{}",
            extra.join("、")
        )));
    }
    Ok(())
}

pub(super) fn read_profile_manifest(path: &Path) -> Result<ConfigProfile, ManagerError> {
    let value: ConfigProfile = read_json_file(path)?;
    Ok(value)
}

pub(super) fn read_backup_meta(path: &Path) -> Result<BackupMeta, ManagerError> {
    read_json_file(path)
}

pub(super) fn read_json_file<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<T, ManagerError> {
    let text = fs::read_to_string(path)
        .map_err(|error| ManagerError::Internal(format!("读取 JSON 失败：{error}")))?;
    serde_json::from_str(&text)
        .map_err(|error| ManagerError::Internal(format!("解析 JSON 失败：{error}")))
}

pub(super) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ManagerError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| ManagerError::Internal(format!("序列化 JSON 失败：{error}")))?;
    write_bytes_atomic(path, &bytes)
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), ManagerError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| ManagerError::Internal(format!("创建目录失败：{error}")))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)
        .map_err(|error| ManagerError::Internal(format!("写入临时文件失败：{error}")))?;
    replace_file_atomic(&tmp, path)
}

pub(super) fn replace_file_atomic(tmp: &Path, target: &Path) -> Result<(), ManagerError> {
    let had_target = target.exists();
    let mut backup: Option<PathBuf> = None;
    if had_target {
        let file_name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config");
        for attempt in 0..1000u32 {
            let candidate =
                target.with_file_name(format!(".{file_name}.old-{}-{attempt}", std::process::id()));
            if !candidate.exists() {
                backup = Some(candidate);
                break;
            }
        }
        let backup_path = backup.as_ref().ok_or_else(|| {
            ManagerError::Internal("替换文件前无法创建唯一备份路径。".to_string())
        })?;
        fs::rename(target, backup_path)
            .map_err(|error| ManagerError::Internal(format!("替换文件前备份失败：{error}")))?;
    }
    if let Err(error) = fs::rename(tmp, target) {
        if let Some(backup_path) = &backup {
            let _ = fs::rename(backup_path, target);
        }
        let _ = fs::remove_file(tmp);
        return Err(ManagerError::Internal(format!("写入文件失败：{error}")));
    }
    if let Some(backup_path) = &backup {
        let _ = fs::remove_file(backup_path);
    }
    Ok(())
}

pub(super) fn write_files_atomic(
    target_dir: &Path,
    client_id: &str,
    files: &[(String, Vec<u8>)],
) -> Result<(), ManagerError> {
    let tmp_dir = target_dir.with_extension("tmp");
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir)
            .map_err(|error| ManagerError::Internal(format!("清理临时配置目录失败：{error}")))?;
    }
    fs::create_dir_all(&tmp_dir)
        .map_err(|error| ManagerError::Internal(format!("创建临时配置目录失败：{error}")))?;
    for (name, bytes) in files {
        validate_profile_path(client_id, name)?;
        let target = tmp_dir.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ManagerError::Internal(format!("创建配置子目录失败：{error}")))?;
        }
        fs::write(&target, bytes).map_err(|error| {
            ManagerError::Internal(format!("写入配置文件 {name} 失败：{error}"))
        })?;
    }
    let old_dir = target_dir.with_extension("old");
    if old_dir.exists() {
        let _ = fs::remove_dir_all(&old_dir);
    }
    if target_dir.exists() {
        fs::rename(target_dir, &old_dir)
            .map_err(|error| ManagerError::Internal(format!("替换配置目录前备份失败：{error}")))?;
    }
    if let Err(error) = fs::rename(&tmp_dir, target_dir) {
        let rollback_error = if old_dir.exists() {
            fs::rename(&old_dir, target_dir).err()
        } else {
            None
        };
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(match rollback_error {
            Some(rollback_error) => ManagerError::Internal(format!(
                "写入配置目录失败：{error}；回滚旧配置目录也失败：{rollback_error}"
            )),
            None => ManagerError::Internal(format!("写入配置目录失败：{error}")),
        });
    }
    if old_dir.exists() {
        let _ = fs::remove_dir_all(&old_dir);
    }
    Ok(())
}

pub(super) fn replace_config_files(
    config_dir: &Path,
    client_id: &str,
    source_files: &[(String, Vec<u8>)],
    remove_paths: &[String],
) -> Result<(), ManagerError> {
    for (path, _) in source_files {
        validate_profile_path(client_id, path)?;
    }
    for path in remove_paths {
        validate_profile_path(client_id, path)?;
    }
    fs::create_dir_all(config_dir)
        .map_err(|error| ManagerError::Internal(format!("创建客户端配置目录失败：{error}")))?;
    for path in remove_paths {
        let target = config_dir.join(path);
        match fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_file() => {
                fs::remove_file(&target).map_err(|error| {
                    ManagerError::Internal(format!("替换配置前删除旧文件失败 {path}：{error}"))
                })?;
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(ManagerError::Internal(format!(
                    "读取旧配置文件信息失败 {path}：{error}"
                )))
            }
        }
    }
    for (path, bytes) in source_files {
        let target = config_dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ManagerError::Internal(format!("创建配置子目录失败：{error}")))?;
        }
        let file_name = target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config");
        let tmp = target.with_file_name(format!(".{file_name}.writing"));
        fs::write(&tmp, bytes)
            .map_err(|error| ManagerError::Internal(format!("写入配置 {path} 失败：{error}")))?;
        replace_file_atomic(&tmp, &target)?;
    }
    Ok(())
}

pub(super) fn apply_files_with_rollback(
    config_dir: &Path,
    client_id: &str,
    target_files: &[(String, Vec<u8>)],
    current_files: &[(String, Vec<u8>)],
    action: &str,
) -> Result<(), ManagerError> {
    let remove_target: Vec<String> = target_files.iter().map(|(path, _)| path.clone()).collect();
    let remove_current: Vec<String> = current_files.iter().map(|(path, _)| path.clone()).collect();
    match replace_config_files(config_dir, client_id, target_files, &remove_current) {
        Ok(()) => Ok(()),
        Err(error) => {
            match replace_config_files(config_dir, client_id, current_files, &remove_target) {
                Ok(()) => Err(ManagerError::Internal(format!("{action}失败：{error}"))),
                Err(rollback_error) => Err(ManagerError::Internal(format!(
                    "{action}失败：{error}；回滚当前配置也失败：{rollback_error}"
                ))),
            }
        }
    }
}

pub(super) fn unique_backup_id(backup_dir: &Path) -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    for suffix in 0..1000u32 {
        let id = if suffix == 0 {
            format!("{millis:013}")
        } else {
            format!("{millis:013}-{suffix:03}")
        };
        if !backup_dir.join(&id).exists() {
            return id;
        }
    }
    format!("{millis:013}-overflow")
}

pub(super) fn prune_backups(backup_dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(backup_dir) else {
        return;
    };
    let mut ids: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| !name.starts_with('.'))
        .collect();
    ids.sort();
    if ids.len() <= keep {
        return;
    }
    let remove_count = ids.len() - keep;
    for id in ids.into_iter().take(remove_count) {
        let _ = fs::remove_dir_all(backup_dir.join(id));
    }
}
