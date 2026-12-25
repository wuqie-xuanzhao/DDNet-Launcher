//! 配置方案（账号式配置档案）：共享配置访问、自动备份与导入导出。
//!
//! 配置方案操作客户端默认共享的 `%APPDATA%\DDNet` / `%APPDATA%\Teeworlds`
//! 中的 `*.cfg` 文件，不触碰 maps / demos / 缓存，也不为版本实例做目录隔离。

use crate::error::ManagerError;
use crate::models::{ConfigBackupEntry, ConfigProfile};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// 每个客户端保留的自动备份数量上限。
const MAX_BACKUPS_PER_CLIENT: usize = 20;
/// 单个配置文件大小上限（避免误纳入异常大文件）。
const MAX_CONFIG_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// 导入配置包的最大条目数。
const MAX_IMPORT_ENTRIES: usize = 128;
/// 导入配置包总解压大小上限。
const MAX_IMPORT_BYTES: u64 = 16 * 1024 * 1024;
mod backend;
mod common;
mod editor;
pub(crate) use common::now_rfc3339;
use common::{is_cfg_file, parse_identity, read_cfg_files};

/// 基于数据根目录与客户端配置根目录的配置方案存储。
#[derive(Clone, Debug)]
pub(crate) struct ConfigProfileStore {
    data_root: PathBuf,
    config_root: PathBuf,
}

/// 持久化的活动方案映射。
#[derive(Default, Serialize, Deserialize)]
struct ActiveProfiles {
    #[serde(default)]
    active: BTreeMap<String, String>,
}

/// 备份元数据文件。
#[derive(Serialize, Deserialize)]
struct BackupMeta {
    entry: ConfigBackupEntry,
}

impl ConfigProfileStore {
    /// 创建配置方案存储。
    pub(crate) fn new(data_root: &Path, config_root: &Path) -> Self {
        Self {
            data_root: data_root.to_path_buf(),
            config_root: config_root.to_path_buf(),
        }
    }

    fn root(&self) -> PathBuf {
        self.data_root.join("config_profiles")
    }

    fn client_dir(&self, client_id: &str) -> Result<PathBuf, ManagerError> {
        validate_client_id(client_id)?;
        Ok(self.root().join(client_id))
    }

    fn profiles_dir(&self, client_id: &str) -> Result<PathBuf, ManagerError> {
        Ok(self.client_dir(client_id)?.join("profiles"))
    }

    fn profile_dir(&self, client_id: &str, profile_id: &str) -> Result<PathBuf, ManagerError> {
        validate_token(profile_id, "配置方案 ID")?;
        Ok(self.profiles_dir(client_id)?.join(profile_id))
    }

    fn backups_dir(&self, client_id: &str) -> Result<PathBuf, ManagerError> {
        Ok(self.client_dir(client_id)?.join("backups"))
    }

    /// 返回客户端共享配置目录。
    ///
    /// DDNet 遵循官方行为：优先 `%APPDATA%\DDNet`，仅在该目录不存在且
    /// `%APPDATA%\Teeworlds` 存在时回退到 Teeworlds 目录。
    pub(crate) fn config_dir(&self, client_id: &str) -> Result<PathBuf, ManagerError> {
        validate_client_id(client_id)?;
        let name = match client_id {
            "teeworlds" => "Teeworlds",
            _ => "DDNet",
        };
        let primary = self.config_root.join(name);
        if client_id == "ddnet" && !primary.is_dir() {
            let fallback = self.config_root.join("Teeworlds");
            if fallback.is_dir() {
                return Ok(fallback);
            }
        }
        Ok(primary)
    }

    /// 自动识别现有 `%APPDATA%\DDNet` / `%APPDATA%\Teeworlds` 配置并生成账号条目。
    ///
    /// 仅在该客户端尚无任何方案，或尚无生效方案时补充“当前配置”账号；
    /// 不会覆盖已有账号或改写客户端配置。
    pub(crate) fn ensure_detected_profiles(
        &self,
        include_teeworlds: bool,
    ) -> Result<(), ManagerError> {
        for client_id in ["ddnet", "teeworlds"] {
            if client_id == "teeworlds" && !include_teeworlds {
                continue;
            }
            let files = read_cfg_files(&self.config_dir(client_id)?)?;
            if files.is_empty() {
                continue;
            }
            let profiles = self
                .list_profiles()?
                .into_iter()
                .filter(|profile| profile.client_id == client_id)
                .collect::<Vec<_>>();
            if profiles.is_empty() {
                let created = self.create_from_current(client_id, "默认配置")?;
                self.set_active(client_id, &created.id)?;
                continue;
            }
            let active = self.load_active_map()?;
            if active.contains_key(client_id) {
                continue;
            }
            if let Some(existing) = profiles
                .iter()
                .find(|profile| self.profile_matches_files(profile, &files))
            {
                self.set_active(client_id, &existing.id)?;
                continue;
            }
            let created = self.create_from_current(client_id, "默认配置")?;
            self.set_active(client_id, &created.id)?;
        }
        Ok(())
    }

    fn profile_matches_files(
        &self,
        profile: &ConfigProfile,
        current_files: &[(String, Vec<u8>)],
    ) -> bool {
        let Ok(profile_dir) = self.profile_dir(&profile.client_id, &profile.id) else {
            return false;
        };
        let Ok(stored) = read_profile_files(&profile_dir) else {
            return false;
        };
        stored.len() == current_files.len()
            && stored
                .iter()
                .zip(current_files.iter())
                .all(|(left, right)| left.0 == right.0 && left.1 == right.1)
    }

    /// 列出全部配置方案（按客户端、名称排序），并标记当前活动方案。
    pub(crate) fn list_profiles(&self) -> Result<Vec<ConfigProfile>, ManagerError> {
        let active = self.load_active_map()?;
        let mut profiles = Vec::new();
        let root = self.root();
        if !root.is_dir() {
            return Ok(profiles);
        }
        for entry in fs::read_dir(&root)
            .map_err(|error| ManagerError::Internal(format!("读取配置方案目录失败：{error}")))?
        {
            let entry = entry.map_err(|error| {
                ManagerError::Internal(format!("读取配置方案条目失败：{error}"))
            })?;
            let client_id = entry.file_name().to_string_lossy().to_string();
            if !is_supported_client(&client_id) {
                continue;
            }
            let profiles_dir = entry.path().join("profiles");
            if !profiles_dir.is_dir() {
                continue;
            }
            for item in fs::read_dir(&profiles_dir)
                .map_err(|error| ManagerError::Internal(format!("读取配置方案失败：{error}")))?
            {
                let item = item.map_err(|error| {
                    ManagerError::Internal(format!("读取配置方案条目失败：{error}"))
                })?;
                let manifest = item.path().join("profile.json");
                if !manifest.is_file() {
                    continue;
                }
                let mut profile = read_profile_manifest(&manifest)?;
                profile.is_active = active
                    .get(&profile.client_id)
                    .is_some_and(|id| id == &profile.id);
                profiles.push(profile);
            }
        }
        profiles.sort_by(|left, right| {
            left.client_id
                .cmp(&right.client_id)
                .then_with(|| left.display_name.cmp(&right.display_name))
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(profiles)
    }

    fn read_profile(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        let profile = self
            .list_profiles()?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| ManagerError::NotFound(format!("配置方案不存在：{profile_id}")))?;
        Ok(profile)
    }

    /// 把当前共享配置保存为新的配置方案，并先自动备份当前配置。
    pub(crate) fn create_from_current(
        &self,
        client_id: &str,
        display_name: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        let display_name = display_name.trim();
        if display_name.is_empty() {
            return Err(ManagerError::Internal("配置方案名称不能为空。".to_string()));
        }
        let config_dir = self.config_dir(client_id)?;
        let files = read_cfg_files(&config_dir)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(format!(
                "在 {} 未找到配置文件，无法创建配置方案。",
                config_dir.display()
            )));
        }
        self.backup_current(client_id, None, "创建方案前自动备份", &files)?;
        let id = self.unique_profile_id(client_id)?;
        let profile_dir = self.profile_dir(client_id, &id)?;
        let created_at = now_rfc3339();
        let profile = ConfigProfile {
            id,
            client_id: client_id.to_string(),
            display_name: display_name.to_string(),
            identity_summary: parse_identity(&files),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
            created_at: created_at.clone(),
            updated_at: created_at,
            is_active: false,
        };
        let result = (|| -> Result<(), ManagerError> {
            write_files_atomic(&profile_dir.join("files"), &files)?;
            write_json_atomic(&profile_dir.join("profile.json"), &profile)?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&profile_dir);
            return Err(error);
        }
        Ok(profile)
    }

    /// 用当前共享配置覆盖指定方案，覆盖前自动备份旧方案内容。
    pub(crate) fn save_current(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let files = read_cfg_files(&self.config_dir(&profile.client_id)?)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "当前配置目录没有可保存的配置文件。".to_string(),
            ));
        }
        let mut updated = profile.clone();
        updated.files = files.iter().map(|(name, _)| name.clone()).collect();
        updated.identity_summary = parse_identity(&files);
        updated.updated_at = now_rfc3339();
        self.backup_profile_files(&profile, "更新方案前自动备份")?;
        let profile_dir = self.profile_dir(&profile.client_id, &profile.id)?;
        write_files_atomic(&profile_dir.join("files"), &files)?;
        write_json_atomic(&profile_dir.join("profile.json"), &updated)?;
        Ok(updated)
    }

    /// 把指定方案应用到共享配置目录；应用前先回写活动方案并自动备份当前配置。
    pub(crate) fn apply(&self, profile_id: &str) -> Result<ConfigProfile, ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let active = self.load_active_map()?;
        if let Some(active_id) = active.get(&profile.client_id) {
            if active_id != &profile.id {
                if let Ok(active_profile) = self.read_profile(active_id) {
                    let _ = self.capture_current_into(&active_profile, "切换方案前自动保存");
                }
            }
        }
        let source_files = read_profile_files(&self.profile_dir(&profile.client_id, &profile.id)?)?;
        if source_files.is_empty() {
            return Err(ManagerError::Internal(
                "目标配置方案没有配置文件，拒绝应用。".to_string(),
            ));
        }
        let config_dir = self.config_dir(&profile.client_id)?;
        let current_files = read_cfg_files(&config_dir)?;
        self.backup_current(
            &profile.client_id,
            Some(profile.id.clone()),
            "应用方案前自动备份",
            &current_files,
        )?;
        if let Err(error) = replace_config_files(&config_dir, &source_files) {
            let _ = replace_config_files(&config_dir, &current_files);
            return Err(error);
        }
        self.set_active(&profile.client_id, &profile.id)?;
        let mut updated = profile;
        updated.is_active = true;
        Ok(updated)
    }

    /// 把当前共享配置回写到活动方案（客户端退出或切换前调用）。
    pub(crate) fn sync_active(
        &self,
        client_id: &str,
    ) -> Result<Option<ConfigProfile>, ManagerError> {
        let active = self.load_active_map()?;
        let Some(profile_id) = active.get(client_id) else {
            return Ok(None);
        };
        let profile = self.read_profile(profile_id)?;
        Ok(Some(self.capture_current_into(
            &profile,
            "回写活动方案前自动备份",
        )?))
    }

    fn capture_current_into(
        &self,
        profile: &ConfigProfile,
        reason: &str,
    ) -> Result<ConfigProfile, ManagerError> {
        let files = read_cfg_files(&self.config_dir(&profile.client_id)?)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "当前配置目录没有可回写的配置文件。".to_string(),
            ));
        }
        self.backup_profile_files(profile, reason)?;
        let mut updated = profile.clone();
        updated.files = files.iter().map(|(name, _)| name.clone()).collect();
        updated.identity_summary = parse_identity(&files);
        updated.updated_at = now_rfc3339();
        let profile_dir = self.profile_dir(&profile.client_id, &profile.id)?;
        write_files_atomic(&profile_dir.join("files"), &files)?;
        write_json_atomic(&profile_dir.join("profile.json"), &updated)?;
        Ok(updated)
    }

    /// 删除非活动方案。
    pub(crate) fn delete(&self, profile_id: &str) -> Result<(), ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let active = self.load_active_map()?;
        if active
            .get(&profile.client_id)
            .is_some_and(|id| id == profile_id)
        {
            return Err(ManagerError::Internal(
                "当前生效的配置方案不能删除，请先切换到其它方案。".to_string(),
            ));
        }
        fs::remove_dir_all(self.profile_dir(&profile.client_id, &profile.id)?)
            .map_err(|error| ManagerError::Internal(format!("删除配置方案失败：{error}")))
    }

    /// 列出指定客户端最近的自动备份。
    pub(crate) fn list_backups(
        &self,
        client_id: &str,
    ) -> Result<Vec<ConfigBackupEntry>, ManagerError> {
        let dir = self.backups_dir(client_id)?;
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for item in fs::read_dir(&dir)
            .map_err(|error| ManagerError::Internal(format!("读取配置备份目录失败：{error}")))?
        {
            let item = item.map_err(|error| {
                ManagerError::Internal(format!("读取配置备份条目失败：{error}"))
            })?;
            let meta_path = item.path().join("backup.json");
            if let Ok(meta) = read_backup_meta(&meta_path) {
                entries.push(meta.entry);
            }
        }
        entries.sort_by(|left, right| right.id.cmp(&left.id));
        Ok(entries)
    }

    /// 恢复指定配置备份到共享配置目录，并在恢复前自动备份当前配置。
    pub(crate) fn restore_backup(
        &self,
        client_id: &str,
        backup_id: &str,
    ) -> Result<(), ManagerError> {
        validate_client_id(client_id)?;
        validate_token(backup_id, "配置备份 ID")?;
        let backup_dir = self.backups_dir(client_id)?.join(backup_id);
        let meta = read_backup_meta(&backup_dir.join("backup.json"))?;
        if meta.entry.client_id != client_id {
            return Err(ManagerError::Internal(
                "配置备份与客户端类型不匹配。".to_string(),
            ));
        }
        let restore_files = read_profile_files(&backup_dir)?;
        if restore_files.is_empty() {
            return Err(ManagerError::Internal(
                "配置备份中没有可恢复的配置文件。".to_string(),
            ));
        }
        let config_dir = self.config_dir(client_id)?;
        let current_files = read_cfg_files(&config_dir)?;
        self.backup_current(
            client_id,
            meta.entry.profile_id.clone(),
            "恢复配置备份前自动备份",
            &current_files,
        )?;
        if let Err(error) = replace_config_files(&config_dir, &restore_files) {
            let _ = replace_config_files(&config_dir, &current_files);
            return Err(error);
        }
        // 让活动账号跟随恢复后的共享配置，避免界面身份与实际配置不一致。
        if let Some(profile_id) = self.load_active_map()?.get(client_id).cloned() {
            if let Ok(profile) = self.read_profile(&profile_id) {
                let _ = self.capture_current_into(&profile, "恢复备份后同步账号");
            }
        }
        Ok(())
    }

    fn backup_current(
        &self,
        client_id: &str,
        profile_id: Option<String>,
        reason: &str,
        files: &[(String, Vec<u8>)],
    ) -> Result<(), ManagerError> {
        if files.is_empty() {
            return Ok(());
        }
        self.write_backup(client_id, profile_id, reason, files)
    }

    fn backup_profile_files(
        &self,
        profile: &ConfigProfile,
        reason: &str,
    ) -> Result<(), ManagerError> {
        let files = read_profile_files(&self.profile_dir(&profile.client_id, &profile.id)?)?;
        self.backup_current(&profile.client_id, Some(profile.id.clone()), reason, &files)
    }

    fn write_backup(
        &self,
        client_id: &str,
        profile_id: Option<String>,
        reason: &str,
        files: &[(String, Vec<u8>)],
    ) -> Result<(), ManagerError> {
        let backup_dir = self.backups_dir(client_id)?;
        fs::create_dir_all(&backup_dir)
            .map_err(|error| ManagerError::Internal(format!("创建配置备份目录失败：{error}")))?;
        let id = unique_backup_id(&backup_dir);
        let dir = backup_dir.join(&id);
        let entry = ConfigBackupEntry {
            id,
            client_id: client_id.to_string(),
            profile_id,
            reason: reason.to_string(),
            created_at: now_rfc3339(),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
        };
        write_files_atomic(&dir.join("files"), files)?;
        write_json_atomic(&dir.join("backup.json"), &BackupMeta { entry })?;
        prune_backups(&backup_dir, MAX_BACKUPS_PER_CLIENT);
        Ok(())
    }

    fn load_active_map(&self) -> Result<BTreeMap<String, String>, ManagerError> {
        let path = self.root().join("active.json");
        if !path.is_file() {
            return Ok(BTreeMap::new());
        }
        let value: ActiveProfiles = read_json_file(&path)?;
        Ok(value.active)
    }

    fn set_active(&self, client_id: &str, profile_id: &str) -> Result<(), ManagerError> {
        let mut map = self.load_active_map()?;
        map.insert(client_id.to_string(), profile_id.to_string());
        let path = self.root().join("active.json");
        write_json_atomic(&path, &ActiveProfiles { active: map })
    }

    fn unique_profile_id(&self, client_id: &str) -> Result<String, ManagerError> {
        let base = format!(
            "profile-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| ManagerError::Internal(format!("系统时间异常：{error}")))?
                .as_millis()
        );
        let root = self.profiles_dir(client_id)?;
        for suffix in 0..1000u32 {
            let id = if suffix == 0 {
                base.clone()
            } else {
                format!("{base}-{suffix}")
            };
            if !root.join(&id).exists() {
                return Ok(id);
            }
        }
        Err(ManagerError::Internal(
            "无法生成唯一配置方案 ID。".to_string(),
        ))
    }

    /// 导出配置方案到 zip 文件；`output_path` 为空时写到默认导出目录。
    pub(crate) fn export_profile(
        &self,
        profile_id: &str,
        output_path: Option<&str>,
    ) -> Result<String, ManagerError> {
        let profile = self.read_profile(profile_id)?;
        let files = read_profile_files(&self.profile_dir(&profile.client_id, &profile.id)?)?;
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
        let result = write_profile_zip(&tmp, &profile, &files);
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
        profile.files = files.iter().map(|(name, _)| name.clone()).collect();
        profile.identity_summary = parse_identity(&files);
        let dir = self.profile_dir(&profile.client_id, &profile.id)?;
        let result = (|| -> Result<(), ManagerError> {
            write_files_atomic(&dir.join("files"), &files)?;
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

fn validate_client_id(client_id: &str) -> Result<(), ManagerError> {
    if is_supported_client(client_id) {
        Ok(())
    } else {
        Err(ManagerError::Internal(format!(
            "当前配置方案仅支持 DDNet / Teeworlds，不支持的客户端：{client_id}"
        )))
    }
}

fn is_supported_client(client_id: &str) -> bool {
    matches!(client_id, "ddnet" | "teeworlds")
}

fn validate_token(value: &str, label: &str) -> Result<(), ManagerError> {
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

fn read_profile_files(profile_dir: &Path) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    let files_dir = profile_dir.join("files");
    if !files_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(&files_dir)
        .map_err(|error| ManagerError::Internal(format!("读取配置方案文件失败：{error}")))?
    {
        let entry = entry.map_err(|error| {
            ManagerError::Internal(format!("读取配置方案文件条目失败：{error}"))
        })?;
        let path = entry.path();
        if !path.is_file() || !is_cfg_file(&path) {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        if size > MAX_CONFIG_FILE_BYTES {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let bytes = fs::read(&path).map_err(|error| {
            ManagerError::Internal(format!("读取方案文件 {name} 失败：{error}"))
        })?;
        files.push((name, bytes));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

fn read_profile_manifest(path: &Path) -> Result<ConfigProfile, ManagerError> {
    let value: ConfigProfile = read_json_file(path)?;
    Ok(value)
}

fn read_backup_meta(path: &Path) -> Result<BackupMeta, ManagerError> {
    read_json_file(path)
}

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ManagerError> {
    let text = fs::read_to_string(path)
        .map_err(|error| ManagerError::Internal(format!("读取 JSON 失败：{error}")))?;
    serde_json::from_str(&text)
        .map_err(|error| ManagerError::Internal(format!("解析 JSON 失败：{error}")))
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ManagerError> {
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

fn replace_file_atomic(tmp: &Path, target: &Path) -> Result<(), ManagerError> {
    let backup = target.with_extension("old");
    let had_target = target.exists();
    if had_target {
        let _ = fs::remove_file(&backup);
        fs::rename(target, &backup)
            .map_err(|error| ManagerError::Internal(format!("替换文件前备份失败：{error}")))?;
    }
    if let Err(error) = fs::rename(tmp, target) {
        if had_target {
            let _ = fs::rename(&backup, target);
        }
        let _ = fs::remove_file(tmp);
        return Err(ManagerError::Internal(format!("写入文件失败：{error}")));
    }
    if had_target {
        let _ = fs::remove_file(&backup);
    }
    Ok(())
}

fn write_files_atomic(target_dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), ManagerError> {
    let tmp_dir = target_dir.with_extension("tmp");
    if tmp_dir.exists() {
        fs::remove_dir_all(&tmp_dir)
            .map_err(|error| ManagerError::Internal(format!("清理临时配置目录失败：{error}")))?;
    }
    fs::create_dir_all(&tmp_dir)
        .map_err(|error| ManagerError::Internal(format!("创建临时配置目录失败：{error}")))?;
    for (name, bytes) in files {
        validate_file_name(name)?;
        fs::write(tmp_dir.join(name), bytes).map_err(|error| {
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
        if old_dir.exists() {
            let _ = fs::rename(&old_dir, target_dir);
        }
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(ManagerError::Internal(format!("写入配置目录失败：{error}")));
    }
    if old_dir.exists() {
        let _ = fs::remove_dir_all(&old_dir);
    }
    Ok(())
}

fn validate_file_name(name: &str) -> Result<(), ManagerError> {
    let path = Path::new(name);
    if name.is_empty()
        || name.len() > 200
        || path.components().count() != 1
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
        || !name.to_ascii_lowercase().ends_with(".cfg")
    {
        return Err(ManagerError::Internal(format!("非法配置文件名：{name}")));
    }
    Ok(())
}

fn replace_config_files(
    config_dir: &Path,
    source_files: &[(String, Vec<u8>)],
) -> Result<(), ManagerError> {
    fs::create_dir_all(config_dir)
        .map_err(|error| ManagerError::Internal(format!("创建客户端配置目录失败：{error}")))?;
    for entry in fs::read_dir(config_dir)
        .map_err(|error| ManagerError::Internal(format!("读取客户端配置目录失败：{error}")))?
    {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取客户端配置条目失败：{error}")))?;
        let path = entry.path();
        if path.is_file() && is_cfg_file(&path) {
            fs::remove_file(&path).map_err(|error| {
                ManagerError::Internal(format!("替换配置前删除旧文件失败：{error}"))
            })?;
        }
    }
    for (name, bytes) in source_files {
        validate_file_name(name)?;
        let target = config_dir.join(name);
        let tmp = config_dir.join(format!(".{name}.writing"));
        fs::write(&tmp, bytes)
            .map_err(|error| ManagerError::Internal(format!("写入配置 {name} 失败：{error}")))?;
        replace_file_atomic(&tmp, &target)?;
    }
    Ok(())
}

fn unique_backup_id(backup_dir: &Path) -> String {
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

fn prune_backups(backup_dir: &Path, keep: usize) {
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

fn write_profile_zip(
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
        validate_file_name(name)?;
        zip.start_file(format!("files/{name}"), options)
            .map_err(|error| ManagerError::Internal(format!("写入配置导出文件失败：{error}")))?;
        zip.write_all(bytes)
            .map_err(|error| ManagerError::Internal(format!("写入配置导出文件失败：{error}")))?;
    }
    zip.finish()
        .map_err(|error| ManagerError::Internal(format!("完成配置导出失败：{error}")))?;
    Ok(())
}

type ImportedProfileBundle = (ConfigProfile, Vec<(String, Vec<u8>)>);

fn read_profile_zip(archive_path: &Path) -> Result<ImportedProfileBundle, ManagerError> {
    let file = fs::File::open(archive_path)
        .map_err(|error| ManagerError::Internal(format!("打开配置导入包失败：{error}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| ManagerError::Internal(format!("读取配置导入包失败：{error}")))?;
    if archive.len() > MAX_IMPORT_ENTRIES {
        return Err(ManagerError::Internal("配置导入包条目过多。".to_string()));
    }
    let mut manifest: Option<ConfigProfile> = None;
    let mut files = Vec::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| ManagerError::Internal(format!("读取配置导入条目失败：{error}")))?;
        let name = entry
            .name()
            .map_err(|error| ManagerError::Internal(format!("读取配置条目名称失败：{error}")))?
            .to_string();
        if entry.is_dir() {
            continue;
        }
        if name == "manifest.json" {
            let size = entry.size();
            if size > MAX_CONFIG_FILE_BYTES {
                return Err(ManagerError::Internal(
                    "配置导入包清单文件过大。".to_string(),
                ));
            }
            let mut text = String::new();
            entry
                .take(MAX_CONFIG_FILE_BYTES + 1)
                .read_to_string(&mut text)
                .map_err(|error| ManagerError::Internal(format!("读取配置清单失败：{error}")))?;
            if text.len() as u64 > MAX_CONFIG_FILE_BYTES {
                return Err(ManagerError::Internal(
                    "配置导入包清单文件过大。".to_string(),
                ));
            }
            manifest =
                Some(serde_json::from_str(&text).map_err(|error| {
                    ManagerError::Internal(format!("解析配置清单失败：{error}"))
                })?);
            continue;
        }
        let Some(file_name) = name.strip_prefix("files/") else {
            return Err(ManagerError::Internal(format!(
                "配置导入包包含不支持的条目：{name}"
            )));
        };
        validate_file_name(file_name)?;
        let size = entry.size();
        total = total.saturating_add(size);
        if size > MAX_CONFIG_FILE_BYTES || total > MAX_IMPORT_BYTES {
            return Err(ManagerError::Internal("配置导入包内容过大。".to_string()));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| ManagerError::Internal(format!("读取配置导入文件失败：{error}")))?;
        files.push((file_name.to_string(), bytes));
    }
    let manifest = manifest
        .ok_or_else(|| ManagerError::Internal("配置导入包缺少 manifest.json。".to_string()))?;
    if files.is_empty() {
        return Err(ManagerError::Internal(
            "配置导入包没有配置文件。".to_string(),
        ));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok((manifest, files))
}

#[cfg(test)]
#[path = "../test/config_profiles.rs"]
mod tests;
