//! 配置方案（账号式配置档案）：共享配置访问、自动备份与导入导出。
//!
//! 配置方案操作客户端默认共享的 `%APPDATA%\DDNet` / `%APPDATA%\Teeworlds`
//! 中的 `*.cfg` 文件，不触碰 maps / demos / 缓存，也不为版本实例做目录隔离。

use crate::error::ManagerError;
use crate::models::{ConfigBackupEntry, ConfigProfile, ConfigProfileFile};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// 每个客户端保留的自动备份数量上限。
const MAX_BACKUPS_PER_CLIENT: usize = 20;
/// 单个配置文件大小上限（避免误纳入异常大文件）。
pub(crate) const MAX_CONFIG_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// 单个 QmClient 配置包（`.qmconfig`）大小上限。
pub(crate) const MAX_QM_CONFIG_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// 单个配置方案可包含的文件数量上限。
pub(crate) const MAX_PROFILE_FILES: usize = 512;
/// 单个配置方案文件总大小上限。
pub(crate) const MAX_PROFILE_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// 导入配置包的最大条目数。
const MAX_IMPORT_ENTRIES: usize = 512;
/// 导入配置包总解压大小上限。
const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;
mod backend;
mod backup;
mod common;
mod editor;
mod export;
mod operations;
mod session;
mod storage;
pub(crate) use common::now_rfc3339;
use common::{collect_profile_files, parse_identity};
use storage::{
    build_file_entries, is_supported_client, read_backup_meta, read_json_file, read_profile_files,
    read_profile_manifest, validate_client_id, validate_profile_manifest, validate_token,
    write_files_atomic, write_json_atomic,
};

/// 基于数据根目录与客户端配置根目录的配置方案存储。
#[derive(Clone, Debug)]
pub(crate) struct ConfigProfileStore {
    data_root: PathBuf,
    config_root: PathBuf,
    /// 便携安装解析出的客户端配置根（client_id -> 目录）。
    portable_roots: BTreeMap<String, PathBuf>,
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
    /// 备份文件摘要清单；旧备份为空时保持兼容读取。
    #[serde(default)]
    file_entries: Vec<ConfigProfileFile>,
}

impl ConfigProfileStore {
    /// 创建配置方案存储。
    pub(crate) fn new(data_root: &Path, config_root: &Path) -> Self {
        Self {
            data_root: data_root.to_path_buf(),
            config_root: config_root.to_path_buf(),
            portable_roots: BTreeMap::new(),
        }
    }

    /// 追加便携客户端解析出的配置根目录。
    pub(crate) fn with_portable_roots(mut self, roots: BTreeMap<String, PathBuf>) -> Self {
        self.portable_roots = roots;
        self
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
    /// QmClient 与 DDNet 共用 `%APPDATA%\DDNet`，不回退 Teeworlds。
    pub(crate) fn config_dir(&self, client_id: &str) -> Result<PathBuf, ManagerError> {
        validate_client_id(client_id)?;
        if let Some(root) = self.portable_roots.get(client_id) {
            return Ok(root.clone());
        }
        let name = match client_id {
            "teeworlds" => "Teeworlds",
            "ddnet" | "qmclient" => "DDNet",
            _ => {
                return Err(ManagerError::Internal(format!(
                    "不支持的配置方案客户端：{client_id}"
                )))
            }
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
    /// 旧接口保持兼容：等价于不识别 QmClient。仅测试保留该入口。
    #[cfg(test)]
    pub(crate) fn ensure_detected_profiles(
        &self,
        include_teeworlds: bool,
    ) -> Result<(), ManagerError> {
        self.ensure_detected_profiles_with_clients(include_teeworlds, false)
    }

    /// 自动识别现有客户端配置并生成账号条目。
    ///
    /// 仅在该客户端尚无任何方案，或尚无生效方案时补充“当前配置”账号；
    /// 不会覆盖已有账号或改写客户端配置。
    pub(crate) fn ensure_detected_profiles_with_clients(
        &self,
        include_teeworlds: bool,
        include_qmclient: bool,
    ) -> Result<(), ManagerError> {
        for client_id in ["ddnet", "teeworlds", "qmclient"] {
            if client_id == "teeworlds" && !include_teeworlds {
                continue;
            }
            if client_id == "qmclient" && !include_qmclient {
                continue;
            }
            let files = collect_profile_files(client_id, &self.config_dir(client_id)?)?;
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
        let Ok(stored) =
            read_profile_files(&profile_dir, &profile.client_id, &profile.file_entries)
        else {
            return false;
        };
        stored.len() == current_files.len()
            && stored
                .iter()
                .zip(current_files.iter())
                .all(|(left, right)| left.0 == right.0 && left.1 == right.1)
    }

    /// 列出全部配置方案（按客户端、名称排序），并标记当前活动方案。
    ///
    /// 单个损坏的 `profile.json` 只跳过并记录错误，不影响其它方案读取。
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
                let mut profile = match read_profile_manifest(&manifest) {
                    Ok(profile) => profile,
                    Err(error) => {
                        log::error!(
                            "skipping invalid config profile manifest {}: {error}",
                            manifest.display()
                        );
                        continue;
                    }
                };
                if let Err(error) = validate_profile_manifest(&profile) {
                    log::error!(
                        "skipping invalid config profile manifest {}: {error}",
                        manifest.display()
                    );
                    continue;
                }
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
        let files = collect_profile_files(client_id, &config_dir)?;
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
            schema_version: 2,
            id,
            client_id: client_id.to_string(),
            display_name: display_name.to_string(),
            identity_summary: parse_identity(&files),
            files: files.iter().map(|(name, _)| name.clone()).collect(),
            file_entries: build_file_entries(client_id, &files)?,
            created_at: created_at.clone(),
            updated_at: created_at,
            is_active: false,
        };
        let result = (|| -> Result<(), ManagerError> {
            write_files_atomic(&profile_dir.join("files"), client_id, &files)?;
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
        let files =
            collect_profile_files(&profile.client_id, &self.config_dir(&profile.client_id)?)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "当前配置目录没有可保存的配置文件。".to_string(),
            ));
        }
        self.backup_profile_files(&profile, "更新方案前自动备份")?;
        let mut updated = profile.clone();
        updated.schema_version = 2;
        updated.files = files.iter().map(|(name, _)| name.clone()).collect();
        updated.file_entries = build_file_entries(&profile.client_id, &files)?;
        updated.identity_summary = parse_identity(&files);
        updated.updated_at = now_rfc3339();
        let profile_dir = self.profile_dir(&profile.client_id, &profile.id)?;
        write_files_atomic(&profile_dir.join("files"), &profile.client_id, &files)?;
        write_json_atomic(&profile_dir.join("profile.json"), &updated)?;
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
        let files =
            collect_profile_files(&profile.client_id, &self.config_dir(&profile.client_id)?)?;
        if files.is_empty() {
            return Err(ManagerError::Internal(
                "当前配置目录没有可回写的配置文件。".to_string(),
            ));
        }
        self.backup_profile_files(profile, reason)?;
        let mut updated = profile.clone();
        updated.schema_version = 2;
        updated.files = files.iter().map(|(name, _)| name.clone()).collect();
        updated.file_entries = build_file_entries(&profile.client_id, &files)?;
        updated.identity_summary = parse_identity(&files);
        updated.updated_at = now_rfc3339();
        let profile_dir = self.profile_dir(&profile.client_id, &profile.id)?;
        write_files_atomic(&profile_dir.join("files"), &profile.client_id, &files)?;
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
        let files = read_profile_files(
            &self.profile_dir(&profile.client_id, &profile.id)?,
            &profile.client_id,
            &profile.file_entries,
        )?;
        self.backup_current(&profile.client_id, Some(profile.id.clone()), reason, &files)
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
}

#[cfg(test)]
#[path = "../test/config_profiles_qmclient.rs"]
mod qmclient_tests;
#[cfg(test)]
#[path = "../test/config_profiles.rs"]
mod tests;
