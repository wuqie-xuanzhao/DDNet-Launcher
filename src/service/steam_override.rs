//! Steam 目录第三方客户端覆盖：官方备份、恢复与默认关闭的自动重新覆盖。

use super::Backend;
use crate::download::install::copy_dir_recursive;
use crate::error::ManagerError;
use crate::models::{SteamOverrideInspection, SteamOverrideRecord, SteamOverrideState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

/// Steam DDNet 应用 ID。
const STEAM_DDNET_APP_ID: &str = "412220";
/// 覆盖清单文件名。
const OVERRIDE_MANIFEST_FILE: &str = "override.json";
/// 官方文件备份目录名。
const OFFICIAL_BACKUP_DIR: &str = "official_backup";
/// 第三方覆盖包缓存目录名。
const PACKAGE_CACHE_DIR: &str = "package";

/// 持久化的覆盖清单包装。
#[derive(Serialize, Deserialize)]
struct StoredOverride {
    record: SteamOverrideRecord,
}

impl Backend {
    /// 检查 Steam 目录的第三方覆盖状态；只读，不写 Steam 目录。
    pub fn steam_override_inspection(
        &self,
        install_dir: &str,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        inspect_override(Path::new(install_dir), &self.data_root)
    }

    /// 把 QmClient / TaterClient 覆盖到 Steam DDNet 目录，先自动备份官方文件。
    ///
    /// 自动重新覆盖默认关闭；用户可在之后显式开启。
    pub fn install_steam_third_party_override(
        &self,
        install_dir: &str,
        package_dir: &str,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        let install = canonical_dir(Path::new(install_dir), "Steam 客户端目录")?;
        ensure_steam_ddnet_dir(&install)?;
        let package = canonical_dir(Path::new(package_dir), "第三方客户端目录")?;
        if package.starts_with(&install) || install.starts_with(&package) {
            return Err(ManagerError::Internal(
                "第三方客户端目录不能与 Steam 目录互相包含。".to_string(),
            ));
        }
        let validated = self.validate_client_dir(&package)?;
        let client_id = crate::client_catalog::normalize_client_id(&validated.client_id);
        if !matches!(client_id, "qmclient" | "taterclient") {
            return Err(ManagerError::Internal(
                "Steam 第三方覆盖仅支持 QmClient / TaterClient。".to_string(),
            ));
        }
        if validated.health != crate::models::ClientHealth::Ok {
            return Err(ManagerError::Internal(
                "第三方客户端目录结构不完整，拒绝覆盖。".to_string(),
            ));
        }
        ensure_override_writable(&install, self)?;
        if self.steam_override_manifest_path(&install).is_file() {
            restore_official_inner(&install, &self.data_root)?;
        }
        let override_dir = self.steam_override_dir(&install);
        let backup_dir = override_dir.join(OFFICIAL_BACKUP_DIR);
        let cache_dir = override_dir.join(PACKAGE_CACHE_DIR);
        reset_dir(&override_dir)?;
        if let Err(error) = copy_dir_recursive(&install, &backup_dir) {
            let _ = fs::remove_dir_all(&override_dir);
            return Err(error);
        }
        if let Err(error) = copy_dir_recursive(&package, &cache_dir) {
            let _ = fs::remove_dir_all(&override_dir);
            return Err(error);
        }
        let official_files = list_relative_files(&backup_dir)?;
        let added_files = match overlay_package(&cache_dir, &install) {
            Ok(added) => added,
            Err(error) => {
                rollback_failed_overlay(&install, &backup_dir, &cache_dir);
                let _ = fs::remove_dir_all(&override_dir);
                return Err(error);
            }
        };
        let executable_relative_path =
            relative_to(&package, Path::new(&validated.executable_path))?;
        let installed_exe_sha256 = sha256_file(&install.join(&executable_relative_path))?;
        let record = SteamOverrideRecord {
            install_dir: normalize_path(&install),
            client_id: client_id.to_string(),
            version: validated.version,
            auto_reapply: false,
            executable_relative_path,
            installed_exe_sha256,
            steam_build_id: read_steam_build_id(&install),
            applied_at: super::config_profiles::now_rfc3339(),
            official_files,
            added_files,
            state: Some(SteamOverrideState::Overridden),
        };
        write_override_manifest(&override_dir, &record)?;
        inspect_override(&install, &self.data_root)
    }

    /// 恢复 Steam 官方文件并删除第三方覆盖记录。
    ///
    /// 仅在当前目录仍处于第三方覆盖生效状态时允许恢复；若 Steam 已更新导致
    /// 覆盖失效（目录通常已是新版官方文件），不能用旧备份倒灌覆盖 Steam 新文件。
    pub fn restore_steam_official_override(
        &self,
        install_dir: &str,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        let install = canonical_dir(Path::new(install_dir), "Steam 客户端目录")?;
        ensure_steam_ddnet_dir(&install)?;
        let inspection = inspect_override(&install, &self.data_root)?;
        if inspection.state != SteamOverrideState::Overridden {
            return Err(ManagerError::Internal(
                "当前 Steam 目录不是第三方覆盖生效状态（Steam 可能已更新官方文件），\
                 不会用旧备份覆盖新版官方文件；请重新覆盖或交由 Steam 校验。"
                    .to_string(),
            ));
        }
        ensure_override_writable(&install, self)?;
        restore_official_inner(&install, &self.data_root)?;
        inspect_override(&install, &self.data_root)
    }

    /// 设置 Steam 更新后是否自动重新覆盖；默认始终为关闭。
    pub fn set_steam_override_auto_reapply(
        &self,
        install_dir: &str,
        enabled: bool,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        let install = canonical_dir(Path::new(install_dir), "Steam 客户端目录")?;
        let Some((override_dir, mut record)) = load_override(&install, &self.data_root)? else {
            return Err(ManagerError::NotFound(
                "该 Steam 目录没有第三方覆盖记录。".to_string(),
            ));
        };
        record.auto_reapply = enabled;
        write_override_manifest(&override_dir, &record)?;
        inspect_override(&install, &self.data_root)
    }

    /// 在自动重新覆盖已开启时，检测 Steam 更新导致的失效并重新应用缓存包。
    pub fn reapply_steam_override_if_needed(
        &self,
        install_dir: &str,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        self.reapply_steam_override_inner(install_dir, false)
    }

    /// 手动把缓存的第三方覆盖包重新应用到 Steam 目录。
    pub fn reapply_steam_override(
        &self,
        install_dir: &str,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        self.reapply_steam_override_inner(install_dir, true)
    }

    fn reapply_steam_override_inner(
        &self,
        install_dir: &str,
        force_manual: bool,
    ) -> Result<SteamOverrideInspection, ManagerError> {
        let install = canonical_dir(Path::new(install_dir), "Steam 客户端目录")?;
        let inspection = inspect_override(&install, &self.data_root)?;
        if inspection.state != SteamOverrideState::Invalidated {
            return Ok(inspection);
        }
        let Some((override_dir, mut record)) = load_override(&install, &self.data_root)? else {
            return Ok(inspection);
        };
        if !record.auto_reapply && !force_manual {
            return Ok(inspection);
        }
        ensure_override_writable(&install, self)?;
        let cache_dir = override_dir.join(PACKAGE_CACHE_DIR);
        if !cache_dir.is_dir() {
            return Err(ManagerError::Internal(
                "第三方覆盖缓存包不存在，无法重新覆盖。".to_string(),
            ));
        }
        reapply_from_cache(&install, &override_dir, &cache_dir, &mut record)?;
        inspect_override(&install, &self.data_root)
    }

    fn steam_override_dir(&self, install_dir: &Path) -> PathBuf {
        override_dir_for(install_dir, &self.data_root)
    }

    fn steam_override_manifest_path(&self, install_dir: &Path) -> PathBuf {
        self.steam_override_dir(install_dir)
            .join(OVERRIDE_MANIFEST_FILE)
    }
}

fn ensure_override_writable(install: &Path, _backend: &Backend) -> Result<(), ManagerError> {
    if crate::process::is_steam_process_running() {
        return Err(ManagerError::Internal(
            "Steam 正在运行，请先关闭 Steam 再操作 Steam 目录覆盖。".to_string(),
        ));
    }
    if crate::process::is_install_dir_busy(install) {
        return Err(ManagerError::Internal(
            "Steam 目录中的客户端正在运行，请先关闭客户端再操作 Steam 目录覆盖。".to_string(),
        ));
    }
    Ok(())
}

fn canonical_dir(path: &Path, label: &str) -> Result<PathBuf, ManagerError> {
    if !path.is_dir() {
        return Err(ManagerError::Internal(format!(
            "{label}不存在：{}",
            path.display()
        )));
    }
    fs::canonicalize(path)
        .map_err(|error| ManagerError::Internal(format!("解析{label}失败：{error}")))
}

fn ensure_steam_ddnet_dir(install: &Path) -> Result<(), ManagerError> {
    let normalized = normalize_path(install).to_ascii_lowercase();
    if normalized.ends_with("/steamapps/common/ddnet") {
        Ok(())
    } else {
        Err(ManagerError::Internal(
            "仅支持 Steam 安装目录（steamapps/common/ddnet）的第三方覆盖。".to_string(),
        ))
    }
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn relative_to(root: &Path, path: &Path) -> Result<String, ManagerError> {
    let canonical = fs::canonicalize(path)
        .map_err(|error| ManagerError::Internal(format!("解析客户端路径失败：{error}")))?;
    let root = fs::canonicalize(root)
        .map_err(|error| ManagerError::Internal(format!("解析根目录失败：{error}")))?;
    let relative = canonical
        .strip_prefix(&root)
        .map_err(|_| ManagerError::Internal("文件不在预期目录内。".to_string()))?;
    verify_relative_path(relative)?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

fn verify_relative_path(path: &Path) -> Result<(), ManagerError> {
    if path.as_os_str().is_empty()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(ManagerError::Internal(format!(
            "非法相对路径：{}",
            path.display()
        )));
    }
    Ok(())
}

fn safe_install_path(install: &Path, relative: &str) -> Result<PathBuf, ManagerError> {
    let relative_path = Path::new(relative);
    verify_relative_path(relative_path)?;
    if relative.contains('\\') || relative.contains(':') {
        return Err(ManagerError::Internal(format!("非法覆盖路径：{relative}")));
    }
    Ok(install.join(relative_path))
}

fn list_relative_files(root: &Path) -> Result<Vec<String>, ManagerError> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry =
            entry.map_err(|error| ManagerError::Internal(format!("遍历目录失败：{error}")))?;
        if entry.file_type().is_file() {
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|_| ManagerError::Internal("目录遍历路径异常。".to_string()))?;
            verify_relative_path(relative)?;
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    files.sort();
    Ok(files)
}

fn overlay_package(package: &Path, install: &Path) -> Result<Vec<String>, ManagerError> {
    let package_files = list_relative_files(package)?;
    let mut added = Vec::new();
    for relative in package_files {
        let source = package.join(&relative);
        let target = safe_install_path(install, &relative)?;
        if !target.exists() {
            added.push(relative.clone());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                ManagerError::Internal(format!("创建覆盖目标目录失败：{error}"))
            })?;
        }
        fs::copy(&source, &target).map_err(|error| {
            ManagerError::Internal(format!("覆盖文件 {relative} 失败：{error}"))
        })?;
    }
    added.sort();
    Ok(added)
}

fn restore_official_inner(install: &Path, data_root: &Path) -> Result<(), ManagerError> {
    let Some((override_dir, record)) = load_override(install, data_root)? else {
        return Ok(());
    };
    let backup_dir = override_dir.join(OFFICIAL_BACKUP_DIR);
    if !backup_dir.is_dir() {
        return Err(ManagerError::Internal(
            "Steam 官方文件备份缺失，无法恢复。".to_string(),
        ));
    }
    let cache_dir = override_dir.join(PACKAGE_CACHE_DIR);
    let backup_files = list_relative_files(&backup_dir)?;
    for added in &record.added_files {
        let target = safe_install_path(install, added)?;
        if !target.is_file() {
            continue;
        }
        let cache_file = cache_dir.join(added);
        // 只有仍是第三方覆盖内容的文件才删除；Steam 更新成官方同名的文件必须保留。
        if !cache_file.is_file() || files_equal(&target, &cache_file) {
            fs::remove_file(&target).map_err(|error| {
                ManagerError::Internal(format!("移除第三方新增文件失败：{error}"))
            })?;
        }
    }
    for relative in backup_files {
        let source = backup_dir.join(&relative);
        let target = safe_install_path(install, &relative)?;
        let cache_file = cache_dir.join(&relative);
        let still_overridden =
            target.is_file() && cache_file.is_file() && files_equal(&target, &cache_file);
        // 覆盖生效时全部备份文件都会被还原；Steam 更新过的文件保持新版官方内容。
        if target.is_file() && !still_overridden {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                ManagerError::Internal(format!("创建官方文件目录失败：{error}"))
            })?;
        }
        fs::copy(&source, &target).map_err(|error| {
            ManagerError::Internal(format!("恢复官方文件 {relative} 失败：{error}"))
        })?;
    }
    fs::remove_dir_all(&override_dir)
        .map_err(|error| ManagerError::Internal(format!("清理覆盖记录失败：{error}")))?;
    Ok(())
}

fn reapply_from_cache(
    install: &Path,
    override_dir: &Path,
    cache_dir: &Path,
    record: &mut SteamOverrideRecord,
) -> Result<(), ManagerError> {
    let cache_exe = cache_dir.join(&record.executable_relative_path);
    let cache_sha = sha256_file(&cache_exe)?;
    if cache_sha != record.installed_exe_sha256 {
        return Err(ManagerError::Internal(
            "缓存的第三方覆盖包与记录哈希不一致，拒绝重新覆盖。".to_string(),
        ));
    }
    let backup_dir = override_dir.join(OFFICIAL_BACKUP_DIR);
    if !backup_dir.is_dir() {
        return Err(ManagerError::Internal(
            "Steam 官方文件备份缺失，无法重新覆盖。".to_string(),
        ));
    }
    // 先移除仍为第三方内容的新增文件；已被 Steam 更新的同名文件保留。
    for added in &record.added_files {
        let target = safe_install_path(install, added)?;
        if !target.is_file() {
            continue;
        }
        let cache_file = cache_dir.join(added);
        if !cache_file.is_file() || files_equal(&target, &cache_file) {
            let _ = fs::remove_file(target);
        }
    }
    reconcile_official_backup(&backup_dir, install, cache_dir)?;
    let official_files = list_relative_files(&backup_dir)?;
    let added_files = match overlay_package(cache_dir, install) {
        Ok(added) => added,
        Err(error) => {
            rollback_failed_overlay(install, &backup_dir, cache_dir);
            return Err(error);
        }
    };
    record.official_files = official_files;
    record.added_files = added_files;
    record.steam_build_id = read_steam_build_id(install);
    record.applied_at = super::config_profiles::now_rfc3339();
    record.state = Some(SteamOverrideState::Overridden);
    write_override_manifest(override_dir, record)?;
    Ok(())
}

/// 重新覆盖前把旧官方备份与当前 Steam 官方文件对齐，避免把第三方残留记作官方备份。
fn reconcile_official_backup(
    backup_dir: &Path,
    install: &Path,
    cache_dir: &Path,
) -> Result<(), ManagerError> {
    let backup_files = list_relative_files(backup_dir)?;
    for relative in &backup_files {
        let backup_file = backup_dir.join(relative);
        let install_file = safe_install_path(install, relative)?;
        let cache_file = cache_dir.join(relative);
        if !install_file.is_file() {
            let _ = fs::remove_file(&backup_file);
        } else if !(cache_file.is_file() && files_equal(&install_file, &cache_file)) {
            fs::copy(&install_file, &backup_file).map_err(|error| {
                ManagerError::Internal(format!("更新官方备份文件 {relative} 失败：{error}"))
            })?;
        }
    }
    let existing: BTreeSet<String> = backup_files.into_iter().collect();
    for relative in list_relative_files(install)? {
        if existing.contains(&relative) {
            continue;
        }
        let install_file = safe_install_path(install, &relative)?;
        let cache_file = cache_dir.join(&relative);
        if cache_file.is_file() && files_equal(&install_file, &cache_file) {
            continue;
        }
        let backup_file = backup_dir.join(&relative);
        if let Some(parent) = backup_file.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                ManagerError::Internal(format!("创建官方备份目录失败：{error}"))
            })?;
        }
        fs::copy(&install_file, &backup_file).map_err(|error| {
            ManagerError::Internal(format!("补充官方备份文件 {relative} 失败：{error}"))
        })?;
    }
    Ok(())
}

/// 覆盖中途失败时按官方备份恢复目录，并清理尚未写入backup的新增文件。
fn rollback_failed_overlay(install: &Path, backup_dir: &Path, cache_dir: &Path) {
    let backup_files: BTreeSet<String> = list_relative_files(backup_dir)
        .unwrap_or_default()
        .into_iter()
        .collect();
    if let Ok(cache_files) = list_relative_files(cache_dir) {
        for relative in cache_files {
            if !backup_files.contains(&relative) {
                if let Ok(target) = safe_install_path(install, &relative) {
                    if target.is_file() {
                        let _ = fs::remove_file(target);
                    }
                }
            }
        }
    }
    for relative in &backup_files {
        let source = backup_dir.join(relative);
        if let Ok(target) = safe_install_path(install, relative) {
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&source, &target);
        }
    }
}

fn files_equal(left: &Path, right: &Path) -> bool {
    let (Ok(mut left_file), Ok(mut right_file)) = (fs::File::open(left), fs::File::open(right))
    else {
        return false;
    };
    let (Ok(left_meta), Ok(right_meta)) = (left_file.metadata(), right_file.metadata()) else {
        return false;
    };
    if left_meta.len() != right_meta.len() {
        return false;
    }
    let mut left_buf = [0u8; 64 * 1024];
    let mut right_buf = [0u8; 64 * 1024];
    loop {
        let Ok(left_read) = left_file.read(&mut left_buf) else {
            return false;
        };
        let Ok(right_read) = right_file.read(&mut right_buf) else {
            return false;
        };
        if left_read != right_read {
            return false;
        }
        if left_read == 0 {
            return true;
        }
        if left_buf[..left_read] != right_buf[..right_read] {
            return false;
        }
    }
}

fn sha256_file(path: &Path) -> Result<String, ManagerError> {
    crate::download::verify::compute_file_sha256_hex(path)
        .map_err(|error| ManagerError::Internal(format!("计算文件哈希失败：{error}")))
}

fn override_dir_for(install: &Path, data_root: &Path) -> PathBuf {
    let canonical = fs::canonicalize(install).unwrap_or_else(|_| install.to_path_buf());
    data_root
        .join("steam_overrides")
        .join(stable_path_key(&canonical))
}

fn stable_path_key(path: &Path) -> String {
    let text = normalize_path(path).to_ascii_lowercase();
    let hash = text
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    format!("{hash:016x}")
}

fn load_override(
    install: &Path,
    data_root: &Path,
) -> Result<Option<(PathBuf, SteamOverrideRecord)>, ManagerError> {
    let override_dir = override_dir_for(install, data_root);
    let path = override_dir.join(OVERRIDE_MANIFEST_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| ManagerError::Internal(format!("读取 Steam 覆盖记录失败：{error}")))?;
    let stored: StoredOverride = serde_json::from_str(&text)
        .map_err(|error| ManagerError::Internal(format!("解析 Steam 覆盖记录失败：{error}")))?;
    Ok(Some((override_dir, stored.record)))
}

fn write_override_manifest(
    override_dir: &Path,
    record: &SteamOverrideRecord,
) -> Result<(), ManagerError> {
    fs::create_dir_all(override_dir)
        .map_err(|error| ManagerError::Internal(format!("创建 Steam 覆盖记录目录失败：{error}")))?;
    let path = override_dir.join(OVERRIDE_MANIFEST_FILE);
    let bytes = serde_json::to_vec_pretty(&StoredOverride {
        record: record.clone(),
    })
    .map_err(|error| ManagerError::Internal(format!("序列化 Steam 覆盖记录失败：{error}")))?;
    let tmp = override_dir.join(format!(
        "{OVERRIDE_MANIFEST_FILE}.tmp-{}",
        std::process::id()
    ));
    fs::write(&tmp, bytes).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        ManagerError::Internal(format!("写入 Steam 覆盖记录失败：{error}"))
    })?;
    fs::rename(&tmp, &path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        ManagerError::Internal(format!("替换 Steam 覆盖记录失败：{error}"))
    })
}

fn inspect_override(
    install_dir: &Path,
    data_root: &Path,
) -> Result<SteamOverrideInspection, ManagerError> {
    let normalized = normalize_path(install_dir).to_ascii_lowercase();
    let is_steam_install = normalized.contains("/steamapps/common/ddnet");
    let Some((_, mut record)) = load_override(install_dir, data_root)? else {
        return Ok(SteamOverrideInspection {
            is_steam_install,
            state: SteamOverrideState::Official,
            record: None,
            message: if is_steam_install {
                "Steam 管理目录，当前未设置第三方覆盖。".to_string()
            } else {
                "该目录不是 Steam DDNet 安装目录。".to_string()
            },
        });
    };
    let exe_path = safe_install_path(install_dir, &record.executable_relative_path)?;
    let actual_sha = fs::metadata(&exe_path)
        .ok()
        .and_then(|_| sha256_file(&exe_path).ok());
    let active = actual_sha.as_deref() == Some(record.installed_exe_sha256.as_str());
    let state = if active {
        SteamOverrideState::Overridden
    } else {
        SteamOverrideState::Invalidated
    };
    record.state = Some(state.clone());
    let message = match state {
        SteamOverrideState::Overridden => {
            if record.auto_reapply {
                "第三方覆盖生效中；Steam 更新后自动重新覆盖已开启。"
            } else {
                "第三方覆盖生效中；Steam 更新后自动重新覆盖默认关闭。"
            }
        }
        _ => {
            if record.auto_reapply {
                "Steam 更新或文件变化导致第三方覆盖失效，可在下次启动前自动重新覆盖。"
            } else {
                "Steam 更新或文件变化导致第三方覆盖失效；自动重新覆盖默认关闭，可手动重新覆盖或恢复官方。"
            }
        }
    }
    .to_string();
    Ok(SteamOverrideInspection {
        is_steam_install,
        state,
        record: Some(record),
        message,
    })
}

fn reset_dir(path: &Path) -> Result<(), ManagerError> {
    if path.exists() {
        fs::remove_dir_all(path)
            .map_err(|error| ManagerError::Internal(format!("清理 Steam 覆盖目录失败：{error}")))?;
    }
    fs::create_dir_all(path)
        .map_err(|error| ManagerError::Internal(format!("创建 Steam 覆盖目录失败：{error}")))
}

fn read_steam_build_id(install: &Path) -> Option<String> {
    let steamapps = install.ancestors().find(|ancestor| {
        ancestor
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
    })?;
    let manifest = steamapps.join(format!("appmanifest_{STEAM_DDNET_APP_ID}.acf"));
    let text = fs::read_to_string(manifest).ok()?;
    parse_build_id(&text)
}

fn parse_build_id(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("\"buildid\"") {
            let original_tail = &line[line.len() - rest.len()..];
            let value = original_tail
                .trim()
                .trim_matches('"')
                .split('"')
                .next()
                .unwrap_or_default()
                .trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "../test/steam_override.rs"]
mod tests;
