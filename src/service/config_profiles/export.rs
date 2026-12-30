//! 配置方案导出与导入实现。

use super::common::{max_file_bytes, parse_identity};
use super::storage::{
    build_file_entries, read_profile_files, replace_file_atomic, validate_client_id,
    validate_profile_manifest, validate_profile_path, verify_file_entries, write_files_atomic,
    write_json_atomic,
};
use super::{
    now_rfc3339, ConfigProfileStore, MAX_CONFIG_FILE_BYTES, MAX_IMPORT_BYTES, MAX_IMPORT_ENTRIES,
    MAX_PROFILE_FILES,
};
use crate::error::ManagerError;
use crate::models::ConfigProfile;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

impl ConfigProfileStore {
    /// 导出配置方案到 zip 文件；`output_path` 为空时写到默认导出目录。
    pub(crate) fn export_profile(
        &self,
        profile_id: &str,
        output_path: Option<&str>,
    ) -> Result<String, ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let files = read_profile_files(
            &self.profile_dir(&profile.client_id, &profile.id)?,
            &profile.client_id,
            &profile.file_entries,
        )?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "配置方案没有可导出的文件。".to_string(),
            ));
        }
        let output = match output_path.map(str::trim).filter(|path| !path.is_empty()) {
            Some(path) => PathBuf::from(path),
            None => self.default_export_path(&profile),
        };
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| ManagerError::Internal(format!("创建导出目录失败：{error}")))?;
        }
        let tmp = output.with_extension("zip.tmp");
        let mut export_profile = profile.clone();
        export_profile.schema_version = 2;
        export_profile.files = files.iter().map(|(path, _)| path.clone()).collect();
        export_profile.file_entries = build_file_entries(&profile.client_id, &files)?;
        let result = write_profile_zip(&tmp, &export_profile, &files);
        match result {
            Ok(()) => {
                replace_file_atomic(&tmp, &output)?;
                Ok(output.to_string_lossy().replace('\\', "/"))
            }
            Err(error) => {
                let _ = fs::remove_file(&tmp);
                Err(error)
            }
        }
    }

    fn default_export_path(&self, profile: &ConfigProfile) -> PathBuf {
        let safe_name: String = profile
            .display_name
            .chars()
            .map(|ch| {
                if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        self.data_root
            .join("exports")
            .join("config_profiles")
            .join(format!(
                "{}-{}-{}.zip",
                profile.client_id, safe_name, profile.id
            ))
    }

    /// 从配置方案 zip 导入为新方案；不自动应用，不覆盖当前配置。
    pub(crate) fn import_profile(
        &self,
        archive_path: &str,
        display_name_override: Option<&str>,
    ) -> Result<ConfigProfile, ManagerError> {
        let archive_path = Path::new(archive_path.trim());
        let (mut profile, files) = read_profile_zip(archive_path)?;
        validate_client_id(&profile.client_id)?;
        if let Some(name) = display_name_override
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            profile.display_name = name.to_string();
        }
        if profile.display_name.trim().is_empty() {
            profile.display_name = "导入的配置方案".to_string();
        }
        let id = self.unique_profile_id(&profile.client_id)?;
        let now = now_rfc3339();
        profile.id = id;
        profile.created_at = now.clone();
        profile.updated_at = now;
        profile.is_active = false;
        profile.schema_version = 2;
        profile.files = files.iter().map(|(name, _)| name.clone()).collect();
        profile.file_entries = build_file_entries(&profile.client_id, &files)?;
        profile.identity_summary = parse_identity(&files);
        let dir = self.profile_dir(&profile.client_id, &profile.id)?;
        let result = (|| -> Result<(), ManagerError> {
            write_files_atomic(&dir.join("files"), &profile.client_id, &files)?;
            write_json_atomic(&dir.join("profile.json"), &profile)?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        Ok(profile)
    }
}

pub(super) fn write_profile_zip(
    path: &Path,
    profile: &ConfigProfile,
    files: &[(String, Vec<u8>)],
) -> Result<(), ManagerError> {
    let file = fs::File::create(path)
        .map_err(|error| ManagerError::Internal(format!("创建配置导出包失败：{error}")))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let manifest = serde_json::to_vec_pretty(profile)
        .map_err(|error| ManagerError::Internal(format!("序列化配置方案失败：{error}")))?;
    zip.start_file("manifest.json", options)
        .map_err(|error| ManagerError::Internal(format!("写入配置清单失败：{error}")))?;
    zip.write_all(&manifest)
        .map_err(|error| ManagerError::Internal(format!("写入配置清单失败：{error}")))?;
    for (name, bytes) in files {
        validate_profile_path(&profile.client_id, name)?;
        zip.start_file(format!("files/{name}"), options)
            .map_err(|error| ManagerError::Internal(format!("写入配置导出文件失败：{error}")))?;
        zip.write_all(bytes)
            .map_err(|error| ManagerError::Internal(format!("写入配置导出文件失败：{error}")))?;
    }
    zip.finish()
        .map_err(|error| ManagerError::Internal(format!("完成配置导出失败：{error}")))?;
    Ok(())
}

type ImportedProfileBundle = (ConfigProfile, Vec<ProfileFileData>);
type ProfileFileData = (String, Vec<u8>);

pub(super) fn read_profile_zip(archive_path: &Path) -> Result<ImportedProfileBundle, ManagerError> {
    let file = fs::File::open(archive_path)
        .map_err(|error| ManagerError::Internal(format!("打开配置导入包失败：{error}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| ManagerError::Internal(format!("读取配置导入包失败：{error}")))?;
    if archive.len() > MAX_IMPORT_ENTRIES {
        return Err(ManagerError::Internal("配置导入包条目过多。".to_string()));
    }
    let manifest = read_zip_manifest(&mut archive)?;
    validate_profile_manifest(&manifest)?;
    let mut files = read_zip_files(&mut archive, &manifest)?;
    if files.is_empty() {
        return Err(ManagerError::Internal(
            "配置导入包没有配置文件。".to_string(),
        ));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    if !manifest.file_entries.is_empty() {
        verify_file_entries(&manifest.client_id, &files, &manifest.file_entries)?;
    }
    Ok((manifest, files))
}

type ProfileZipFile<'a> = zip::read::ZipFile<'a, fs::File>;

fn zip_entry_name(entry: &ProfileZipFile<'_>) -> Result<String, ManagerError> {
    entry
        .name()
        .map(|name| name.into_owned())
        .map_err(|error| ManagerError::Internal(format!("读取配置条目名称失败：{error}")))
}

fn read_zip_manifest(
    archive: &mut zip::ZipArchive<fs::File>,
) -> Result<ConfigProfile, ManagerError> {
    let mut manifest: Option<ConfigProfile> = None;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| ManagerError::Internal(format!("读取配置导入条目失败：{error}")))?;
        if entry.is_dir() || zip_entry_name(&entry)? != "manifest.json" {
            continue;
        }
        if manifest.is_some() {
            return Err(ManagerError::Internal(
                "配置导入包包含重复的 manifest.json。".to_string(),
            ));
        }
        let mut text = String::new();
        (&mut entry)
            .take(MAX_CONFIG_FILE_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|error| ManagerError::Internal(format!("读取配置清单失败：{error}")))?;
        if text.len() as u64 > MAX_CONFIG_FILE_BYTES {
            return Err(ManagerError::Internal(
                "配置导入包清单文件过大。".to_string(),
            ));
        }
        manifest = Some(
            serde_json::from_str(&text)
                .map_err(|error| ManagerError::Internal(format!("解析配置清单失败：{error}")))?,
        );
    }
    manifest.ok_or_else(|| ManagerError::Internal("配置导入包缺少 manifest.json。".to_string()))
}

fn read_zip_files(
    archive: &mut zip::ZipArchive<fs::File>,
    manifest: &ConfigProfile,
) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| ManagerError::Internal(format!("读取配置导入条目失败：{error}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = zip_entry_name(&entry)?;
        if name == "manifest.json" {
            continue;
        }
        let Some(file_path) = name.strip_prefix("files/") else {
            return Err(ManagerError::Internal(format!(
                "配置导入包包含不支持的条目：{name}"
            )));
        };
        let file_path = file_path.to_string();
        validate_profile_path(&manifest.client_id, &file_path)?;
        validate_zip_file_entry(&entry, manifest, &file_path, &files)?;
        let mut bytes = Vec::new();
        let limit = max_file_bytes(&manifest.client_id, &file_path);
        (&mut entry)
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| ManagerError::Internal(format!("读取配置导入文件失败：{error}")))?;
        if bytes.len() as u64 > limit {
            return Err(ManagerError::Internal(format!(
                "配置导入文件超过大小上限：{file_path}"
            )));
        }
        total = total.saturating_add(bytes.len() as u64);
        if total > MAX_IMPORT_BYTES {
            return Err(ManagerError::Internal(
                "配置导入包内容超过总大小上限。".to_string(),
            ));
        }
        files.push((file_path, bytes));
    }
    Ok(files)
}

fn validate_zip_file_entry(
    entry: &ProfileZipFile<'_>,
    manifest: &ConfigProfile,
    file_path: &str,
    files: &[ProfileFileData],
) -> Result<(), ManagerError> {
    if files.iter().any(|(existing, _)| existing == file_path) {
        return Err(ManagerError::Internal(format!(
            "配置导入包包含重复文件：{file_path}"
        )));
    }
    if files.len() >= MAX_PROFILE_FILES {
        return Err(ManagerError::Internal(format!(
            "配置导入包文件数量超过上限（{MAX_PROFILE_FILES} 个）。"
        )));
    }
    let limit = max_file_bytes(&manifest.client_id, file_path);
    if entry.size() > limit {
        return Err(ManagerError::Internal(format!(
            "配置导入文件超过大小上限：{file_path}"
        )));
    }
    Ok(())
}
