//! 存储与备份：数据目录分析、本地备份创建/恢复/删除与过期缓存清理。

mod analysis;
mod backup_files;

/// 存储分析数据类型：分类、明细与汇总结果。
pub use analysis::{StorageAnalysis, StorageCategory, StorageCategoryKind, StorageItem};

use super::Backend;
use crate::error::ManagerError;
use crate::onboarding::LauncherState;
use crate::paths;
use backup_files::{
    backup_id_base, copy_tree, is_backup_id_shape, list_backups, load_restore_source,
    read_backup_meta, unique_backup_id, validate_backup_id, verify_backup_launcher_state,
    write_backup_meta, BACKUP_META_FILE,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 存在进行中的下载或安装任务时的统一拒绝文案。
const BUSY_MESSAGE: &str = "有正在进行的下载或安装任务，请等待完成后再进行存储操作。";
/// 存储维护操作进行中时拒绝其他写入操作的文案。
const MAINTENANCE_MESSAGE: &str = "存储恢复或缓存清理正在进行，请稍候再试。";
/// 恢复备份时检测到游戏仍在运行的中文拒绝文案。
const RUNNING_CLIENT_MESSAGE: &str = "检测到客户端正在运行，请先关闭游戏后再恢复备份。";

/// 单个备份目录的摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupEntry {
    /// 备份目录名，同时作为恢复/删除时的稳定标识。
    pub id: String,
    /// 备份创建时间（UTC RFC3339）。
    pub created_at: String,
    /// 备份目录占用的总字节数。
    pub size_bytes: u64,
    /// 备份目录中的普通文件数量。
    pub file_count: usize,
    /// 备份中是否包含启动器状态配置文件。
    pub has_launcher_state: bool,
    /// 备份中是否包含配置方案目录（含 QmClient 凭据）。
    pub has_config_profiles: bool,
}

/// 数据目录、缓存与备份仓库的存储概览。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageOverview {
    /// 应用数据根目录。
    pub data_dir: String,
    /// 应用缓存根目录。
    pub cache_dir: String,
    /// SQLite 数据库文件路径。
    pub database_path: String,
    /// SQLite 数据库占用字节数（含 `-wal` 与 `-shm` 侧车文件）。
    pub database_bytes: u64,
    /// 启动器状态配置文件路径。
    pub state_path: String,
    /// 启动器状态配置文件字节数。
    pub state_bytes: u64,
    /// 缓存目录占用字节数。
    pub cache_bytes: u64,
    /// 当前生效的备份仓库目录。
    pub backup_dir: String,
    /// 全部有效备份占用的总字节数。
    pub backup_bytes: u64,
    /// 有效备份数量。
    pub backup_count: usize,
    /// 有效备份列表（按创建时间倒序）。
    pub backups: Vec<BackupEntry>,
    /// 按分类汇总的存储占用与明细。
    pub analysis: StorageAnalysis,
    /// 当前是否处于便携模式。
    pub portable: bool,
}

/// 存储与备份操作的统一结果。
#[derive(Clone, Debug)]
pub struct StorageOutcome {
    /// 操作完成后的最新存储概览。
    pub overview: StorageOverview,
    /// 成功时给用户的一次性提示；仅加载概览时为 `None`。
    pub message: Option<String>,
    /// 从备份恢复出来的启动器状态配置（备份不包含或写入失败时为 `None`）。
    pub restored_launcher_state: Option<LauncherState>,
    /// 非致命警告（例如开机自启注册表同步失败）。
    pub warnings: Vec<String>,
    /// 本次操作是否恢复了数据库与配置数据。
    pub data_restored: bool,
}

/// 存储维护操作的 RAII 守卫：离开作用域时自动释放维护标记。
struct MaintenanceGuard<'a> {
    /// 共享的维护中标记。
    flag: &'a AtomicBool,
}

impl Drop for MaintenanceGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

impl Backend {
    /// 读取数据目录、缓存与备份仓库的占用概览。
    pub fn storage_overview(&self, backup_dir: &str) -> Result<StorageOverview, ManagerError> {
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        fs::create_dir_all(&backup_root)
            .map_err(|error| ManagerError::Internal(format!("创建备份目录失败：{error}")))?;
        build_overview(&self.data_root, &self.cache_dir, &backup_root)
    }

    /// 拒绝在其他写入操作期间执行存储恢复或清理。
    pub(crate) fn ensure_storage_idle(&self) -> Result<(), ManagerError> {
        if self.storage_maintenance.load(Ordering::SeqCst) {
            return Err(ManagerError::Internal(MAINTENANCE_MESSAGE.to_string()));
        }
        Ok(())
    }

    /// 创建一份包含数据库快照与启动器状态配置的备份。
    pub fn create_backup(&self, backup_dir: &str) -> Result<StorageOutcome, ManagerError> {
        let _maintenance = self.begin_storage_maintenance()?;
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        fs::create_dir_all(&backup_root)
            .map_err(|error| ManagerError::Internal(format!("创建备份目录失败：{error}")))?;
        let now = OffsetDateTime::now_utc();
        let created_at = now
            .format(&Rfc3339)
            .map_err(|error| ManagerError::Internal(format!("格式化备份时间失败：{error}")))?;
        let id = unique_backup_id(&backup_root, &backup_id_base(now));
        let tmp_dir = backup_root.join(format!(".creating-{id}"));
        if tmp_dir.exists() {
            let _ = fs::remove_dir_all(&tmp_dir);
        }
        fs::create_dir_all(&tmp_dir)
            .map_err(|error| ManagerError::Internal(format!("创建备份临时目录失败：{error}")))?;
        let result = self.populate_backup(&tmp_dir, &created_at);
        match result {
            Ok((has_launcher_state, has_config_profiles)) => {
                let final_dir = backup_root.join(&id);
                if let Err(error) = fs::rename(&tmp_dir, &final_dir) {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return Err(ManagerError::Internal(format!(
                        "完成备份目录写入失败：{error}"
                    )));
                }
                let mut warnings = Vec::new();
                let overview = self.overview_or_fallback(&backup_root, &mut warnings);
                let message = match (has_launcher_state, has_config_profiles) {
                    (true, true) => {
                        format!("已创建备份 {id}（数据库、启动器配置与配置方案）。")
                    }
                    (true, false) => format!("已创建备份 {id}（数据库与启动器配置）。"),
                    (false, true) => format!("已创建备份 {id}（数据库与配置方案）。"),
                    (false, false) => {
                        format!("已创建备份 {id}（当前没有启动器配置或配置方案，仅包含数据库）。")
                    }
                };
                Ok(StorageOutcome {
                    overview,
                    message: Some(message),
                    restored_launcher_state: None,
                    warnings,
                    data_restored: false,
                })
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&tmp_dir);
                Err(error)
            }
        }
    }

    /// 从指定备份恢复数据库与启动器状态配置。
    pub fn restore_backup(
        &self,
        backup_dir: &str,
        backup_id: &str,
    ) -> Result<StorageOutcome, ManagerError> {
        let maintenance = self.begin_storage_maintenance()?;
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        let source = load_restore_source(&backup_root, backup_id)?;
        self.ensure_no_active_operations()?;
        self.ensure_no_running_clients_for_restore()?;
        let previous_autostart = self.load_settings().map(|s| s.autostart).unwrap_or(false);
        let rollback_db = self.data_root.join(format!(
            ".restore-rollback-{}-{}.sqlite",
            std::process::id(),
            OffsetDateTime::now_utc().unix_timestamp_nanos()
        ));
        self.registry.snapshot_database_to(&rollback_db)?;
        if let Err(error) = self.registry.restore_database_from(&source.database) {
            let rollback_result = self.registry.restore_database_from(&rollback_db);
            let message = match rollback_result {
                Ok(()) => {
                    let _ = fs::remove_file(&rollback_db);
                    format!("恢复数据库失败，已回滚到恢复前数据库：{error}")
                }
                Err(rollback_error) => format!(
                    "恢复数据库失败：{error}；回滚恢复前数据库也失败：{rollback_error}；恢复前数据库快照保留在 {} 以便手动处理。",
                    rollback_db.display()
                ),
            };
            return Err(ManagerError::Internal(message));
        }
        if let Some(config_profiles) = &source.config_profiles {
            if let Err(error) = restore_config_profiles_dir(
                config_profiles,
                &self.data_root.join("config_profiles"),
            ) {
                let rollback_result = self.registry.restore_database_from(&rollback_db);
                let message = match rollback_result {
                    Ok(()) => {
                        let _ = fs::remove_file(&rollback_db);
                        format!(
                            "配置方案目录恢复失败，已回滚数据库：{error}；备份 {} 仍保留。",
                            source.id
                        )
                    }
                    Err(rollback_error) => format!(
                        "配置方案目录恢复失败：{error}；数据库回滚也失败：{rollback_error}；恢复前数据库快照保留在 {} 以便手动处理；备份 {} 仍保留。",
                        rollback_db.display(),
                        source.id
                    ),
                };
                return Err(ManagerError::Internal(message));
            }
        }
        let _ = fs::remove_file(&rollback_db);
        let mut warnings = Vec::new();
        if let Err(error) = self.reload_recovered_download_jobs() {
            warnings.push(format!("重新加载下载恢复列表失败：{error}"));
        }
        let restored_launcher_state =
            self.apply_restored_launcher_state(source.launcher_state, &mut warnings);
        self.reconcile_autostart_after_restore(previous_autostart, &mut warnings);
        drop(maintenance);
        // 备份中可能残留打开中的游玩会话；维护锁释放后再结算，允许配置收尾正常执行。
        self.settle_open_play_sessions();
        self.settle_orphan_temp_sessions();
        let overview = self.overview_or_fallback(&backup_root, &mut warnings);
        Ok(StorageOutcome {
            overview,
            message: Some(format!("已从备份 {} 恢复数据。", source.id)),
            restored_launcher_state,
            warnings,
            data_restored: true,
        })
    }

    /// 删除指定备份目录（不影响当前应用数据）。
    pub fn delete_backup(
        &self,
        backup_dir: &str,
        backup_id: &str,
    ) -> Result<StorageOutcome, ManagerError> {
        let _maintenance = self.begin_storage_maintenance()?;
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        let id = validate_backup_id(backup_id)?;
        let path = backup_root.join(&id);
        if read_backup_meta(&path).is_err() {
            return Err(ManagerError::Internal(format!(
                "备份 {id} 不存在或不是有效的备份目录。"
            )));
        }
        fs::remove_dir_all(&path)
            .map_err(|error| ManagerError::Internal(format!("删除备份失败：{error}")))?;
        let mut warnings = Vec::new();
        let overview = self.overview_or_fallback(&backup_root, &mut warnings);
        Ok(StorageOutcome {
            overview,
            message: Some(format!("已删除备份 {id}。")),
            restored_launcher_state: None,
            warnings,
            data_restored: false,
        })
    }

    /// 清理超过保留期的下载缓存文件并返回操作结果。
    pub fn clear_expired_cache(&self, backup_dir: &str) -> Result<StorageOutcome, ManagerError> {
        let _maintenance = self.begin_storage_maintenance()?;
        self.ensure_no_active_operations()?;
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        fs::create_dir_all(&backup_root)
            .map_err(|error| ManagerError::Internal(format!("创建备份目录失败：{error}")))?;
        // 先确认备份仓库可读，避免已经删除缓存文件后才发现无法刷新界面；完整分析只在清理后执行一次。
        let _ = list_backups(&backup_root)?;
        let downloads_dir = self.cache_dir.join("downloads");
        let removed = crate::download::cleanup_expired_cache_files(&downloads_dir, None)?;
        let mut warnings = Vec::new();
        let overview = self.overview_or_fallback(&backup_root, &mut warnings);
        let message = if removed == 0 {
            "没有超过保留期（30 天）的下载缓存文件。".to_string()
        } else {
            format!("已清理 {removed} 个过期缓存文件。")
        };
        Ok(StorageOutcome {
            overview,
            message: Some(message),
            restored_launcher_state: None,
            warnings,
            data_restored: false,
        })
    }

    /// 校验备份仓库内全部备份的元数据、数据库完整性与启动器配置。
    pub fn verify_backups(&self, backup_dir: &str) -> Result<StorageOutcome, ManagerError> {
        let _maintenance = self.begin_storage_maintenance()?;
        let backup_root = self.resolve_backup_dir(backup_dir)?;
        let ids = backup_candidates(&backup_root)?;
        let mut failures = Vec::new();
        for id in &ids {
            if let Err(error) = self.verify_backup_entry(&backup_root, id) {
                failures.push(format!("{id}（{error}）"));
            }
        }
        if !failures.is_empty() {
            return Err(ManagerError::Internal(format!(
                "{} 份备份校验失败：{}",
                failures.len(),
                failures.join("；")
            )));
        }
        let overview = build_overview(&self.data_root, &self.cache_dir, &backup_root)?;
        let message = if ids.is_empty() {
            "当前没有可校验的备份。".to_string()
        } else {
            format!("已校验 {} 份备份，全部可用。", ids.len())
        };
        Ok(StorageOutcome {
            overview,
            message: Some(message),
            restored_launcher_state: None,
            warnings: Vec::new(),
            data_restored: false,
        })
    }

    /// 校验单份备份：读取来源、严格检查元数据一致性并比对数据库结构。
    fn verify_backup_entry(&self, backup_root: &Path, backup_id: &str) -> Result<(), ManagerError> {
        let source = load_restore_source(backup_root, backup_id)?;
        verify_backup_launcher_state(backup_root, backup_id)?;
        self.registry.validate_backup_schema(&source.database)
    }

    /// 获取独占维护标记；已有维护操作时拒绝并发执行。
    fn begin_storage_maintenance(&self) -> Result<MaintenanceGuard<'_>, ManagerError> {
        self.storage_maintenance
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| ManagerError::Internal(MAINTENANCE_MESSAGE.to_string()))?;
        Ok(MaintenanceGuard {
            flag: &self.storage_maintenance,
        })
    }

    /// 组装备份操作后的存储概览；刷新失败时退回基础概览并记录警告。
    fn overview_or_fallback(
        &self,
        backup_root: &Path,
        warnings: &mut Vec<String>,
    ) -> StorageOverview {
        match build_overview(&self.data_root, &self.cache_dir, backup_root) {
            Ok(overview) => overview,
            Err(error) => {
                warnings.push(format!("刷新存储概览失败：{error}"));
                assemble_overview(&self.data_root, &self.cache_dir, backup_root, Vec::new())
            }
        }
    }

    /// 恢复前拒绝存在正在运行的默认客户端或已记录游玩会话的客户端。
    fn ensure_no_running_clients_for_restore(&self) -> Result<(), ManagerError> {
        if let Some(client) = self.registry.get_default_client()? {
            if self
                .is_client_running(Path::new(&client.executable_path))
                .unwrap_or(false)
            {
                return Err(ManagerError::Internal(RUNNING_CLIENT_MESSAGE.to_string()));
            }
        }
        for session in self.registry.list_open_play_sessions()? {
            if crate::process::is_client_running(Path::new(&session.executable_path))
                .unwrap_or(false)
            {
                return Err(ManagerError::Internal(RUNNING_CLIENT_MESSAGE.to_string()));
            }
        }
        Ok(())
    }

    /// 解析备份目录：空串使用数据根目录下的 `backups`，自定义目录必须是绝对路径。
    fn resolve_backup_dir(&self, backup_dir: &str) -> Result<PathBuf, ManagerError> {
        let trimmed = backup_dir.trim();
        if trimmed.is_empty() {
            return Ok(self.data_root.join(paths::BACKUP_DIR_NAME));
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            return Err(ManagerError::Internal(
                "备份目录必须是绝对路径。".to_string(),
            ));
        }
        Ok(path)
    }

    /// 拒绝在下载、校验、安装或官方版本安装进行中执行恢复/清缓存。
    fn ensure_no_active_operations(&self) -> Result<(), ManagerError> {
        if self.manager.has_active_operations()? {
            return Err(ManagerError::Internal(BUSY_MESSAGE.to_string()));
        }
        if self.official_install_busy.load(Ordering::SeqCst) {
            return Err(ManagerError::Internal(BUSY_MESSAGE.to_string()));
        }
        let starts_idle = self
            .download_starts
            .lock()
            .map_err(|_| ManagerError::Internal("download start state is poisoned".to_string()))?
            .is_empty();
        if !starts_idle {
            return Err(ManagerError::Internal(BUSY_MESSAGE.to_string()));
        }
        Ok(())
    }

    /// 把数据库快照、启动器状态与配置方案目录写入备份临时目录。
    fn populate_backup(
        &self,
        target_dir: &Path,
        created_at: &str,
    ) -> Result<(bool, bool), ManagerError> {
        let database_target = target_dir.join(paths::DATABASE_FILE_NAME);
        self.registry.snapshot_database_to(&database_target)?;
        let state_source = self.data_root.join(paths::LAUNCHER_STATE_FILE_NAME);
        let has_launcher_state = state_source.is_file();
        if has_launcher_state {
            fs::copy(
                &state_source,
                target_dir.join(paths::LAUNCHER_STATE_FILE_NAME),
            )
            .map_err(|error| {
                ManagerError::Internal(format!("复制启动器配置到备份失败：{error}"))
            })?;
        }
        let config_profiles_source = self.data_root.join("config_profiles");
        let has_config_profiles = config_profiles_source.is_dir();
        if has_config_profiles {
            copy_tree(&config_profiles_source, &target_dir.join("config_profiles"))?;
        }
        write_backup_meta(
            target_dir,
            created_at,
            has_launcher_state,
            has_config_profiles,
        )?;
        Ok((has_launcher_state, has_config_profiles))
    }

    /// 清空内存任务并从恢复后的注册表重新加载下载恢复项。
    fn reload_recovered_download_jobs(&self) -> Result<(), ManagerError> {
        self.manager.clear_all()?;
        self.manager.recover_from_registry(&self.registry)?;
        Ok(())
    }

    /// 把备份中的启动器状态写回磁盘；写入失败只记录警告并返回 `None`。
    fn apply_restored_launcher_state(
        &self,
        launcher_state: Option<LauncherState>,
        warnings: &mut Vec<String>,
    ) -> Option<LauncherState> {
        let mut state = launcher_state?;
        let target = self.data_root.join(paths::LAUNCHER_STATE_FILE_NAME);
        if let Err(error) = state.save(&target) {
            warnings.push(format!("写入启动器配置失败：{error}"));
            return None;
        }
        Some(state)
    }

    /// 恢复后仅在开机自启设置发生变化时同步 Windows 注册表项。
    fn reconcile_autostart_after_restore(
        &self,
        previous_autostart: bool,
        warnings: &mut Vec<String>,
    ) {
        let restored_autostart = match self.load_settings() {
            Ok(settings) => settings.autostart,
            Err(error) => {
                warnings.push(format!("读取恢复后的设置失败：{error}"));
                return;
            }
        };
        if restored_autostart == previous_autostart {
            return;
        }
        #[cfg(target_os = "windows")]
        if let Err(error) = super::system::set_autostart_registry(restored_autostart) {
            warnings.push(format!("同步开机自启失败：{error}"));
        }
        #[cfg(not(target_os = "windows"))]
        let _ = restored_autostart;
    }
}

/// 以临时目录 + 原子重命名恢复配置方案目录；失败时保留原目录。
fn restore_config_profiles_dir(source: &Path, target: &Path) -> Result<(), ManagerError> {
    let suffix = format!("restore-{}", std::process::id());
    let staged = target.with_extension(&suffix);
    let old = target.with_extension(format!("old-{}", std::process::id()));
    if staged.exists() {
        fs::remove_dir_all(&staged)
            .map_err(|error| ManagerError::Internal(format!("清理旧恢复临时目录失败：{error}")))?;
    }
    copy_tree(source, &staged)?;
    if old.exists() {
        fs::remove_dir_all(&old)
            .map_err(|error| ManagerError::Internal(format!("清理旧回滚目录失败：{error}")))?;
    }
    let had_target = target.exists();
    if had_target {
        fs::rename(target, &old).map_err(|error| {
            ManagerError::Internal(format!("备份当前配置方案目录失败：{error}"))
        })?;
    }
    if let Err(error) = fs::rename(&staged, target) {
        let rollback_error = if had_target {
            fs::rename(&old, target).err()
        } else {
            None
        };
        let _ = fs::remove_dir_all(&staged);
        let detail = match rollback_error {
            Some(rollback) => {
                format!("安装恢复的配置方案目录失败：{error}；恢复旧配置方案目录也失败：{rollback}")
            }
            None => format!("安装恢复的配置方案目录失败：{error}"),
        };
        return Err(ManagerError::Internal(detail));
    }
    if old.exists() {
        let _ = fs::remove_dir_all(&old);
    }
    Ok(())
}

/// 列出备份仓库中的备份目录标识（含元数据已损坏但留有备份文件的目录）。
fn backup_candidates(backup_root: &Path) -> Result<Vec<String>, ManagerError> {
    let entries = match fs::read_dir(backup_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(ManagerError::Internal(format!("读取备份目录失败：{error}")));
        }
    };
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取备份目录项失败：{error}")))?;
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let path = entry.path();
        let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if id.starts_with('.') {
            continue;
        }
        let has_meta = path.join(BACKUP_META_FILE).is_file();
        let has_database = path.join(paths::DATABASE_FILE_NAME).is_file();
        let looks_like_backup = has_meta || (has_database && is_backup_id_shape(id));
        if !looks_like_backup {
            continue;
        }
        ids.push(id.to_string());
    }
    ids.sort();
    Ok(ids)
}

/// 读取备份列表并组装存储占用概览。
fn build_overview(
    data_root: &Path,
    cache_dir: &Path,
    backup_root: &Path,
) -> Result<StorageOverview, ManagerError> {
    let backups = list_backups(backup_root)?;
    Ok(assemble_overview(
        data_root,
        cache_dir,
        backup_root,
        backups,
    ))
}

/// 基于已有备份列表组装存储占用概览（基础文件大小统计不返回错误）。
fn assemble_overview(
    data_root: &Path,
    cache_dir: &Path,
    backup_root: &Path,
    backups: Vec<BackupEntry>,
) -> StorageOverview {
    let backup_bytes = backups.iter().map(|entry| entry.size_bytes).sum();
    let analysis = analysis::build_analysis(data_root, cache_dir, backup_root, &backups);
    let category_bytes = |kind: StorageCategoryKind| {
        analysis
            .categories
            .iter()
            .find(|category| category.kind == kind)
            .map_or(0, |category| category.size_bytes)
    };
    let database_path = data_root.join(paths::DATABASE_FILE_NAME);
    let state_path = data_root.join(paths::LAUNCHER_STATE_FILE_NAME);
    StorageOverview {
        data_dir: paths::normalize_path_text(data_root),
        cache_dir: paths::normalize_path_text(cache_dir),
        database_path: paths::normalize_path_text(&database_path),
        database_bytes: category_bytes(StorageCategoryKind::Database),
        state_path: paths::normalize_path_text(&state_path),
        state_bytes: category_bytes(StorageCategoryKind::LauncherState),
        cache_bytes: category_bytes(StorageCategoryKind::Cache),
        backup_dir: paths::normalize_path_text(backup_root),
        backup_bytes,
        backup_count: backups.len(),
        backups,
        analysis,
        portable: paths::is_portable(),
    }
}

#[cfg(test)]
#[path = "../test/service_storage.rs"]
mod tests;
