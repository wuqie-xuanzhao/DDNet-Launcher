//! 存储分析：按启动器自有数据分类统计占用与明细。

mod scan;

use super::BackupEntry;
use crate::paths;
use scan::{canonical_or_absolute, nested_owned, scan_tree, sort_items, ScanSpec, ScannedTree};
use std::fs;
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub(super) use scan::tree_stats;

/// 配置方案目录名。
const CONFIG_PROFILES_DIR_NAME: &str = "config_profiles";
/// 受管客户端程序目录名。
const CLIENTS_DIR_NAME: &str = "clients";
/// 受管版本实例目录名。
const INSTANCES_DIR_NAME: &str = "instances";
/// SQLite WAL 侧车文件后缀。
const WAL_SUFFIX: &str = "-wal";
/// SQLite 共享内存侧车文件后缀。
const SHM_SUFFIX: &str = "-shm";
/// 缓存根目录与数据根目录重合时的固定缓存子目录。
const CACHE_SUBDIRS: [&str; 3] = ["downloads", "manifests", "staging"];

/// 存储分析分类标识，用于界面展示、配色与展开状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StorageCategoryKind {
    /// 下载缓存、清单缓存与解压暂存。
    Cache,
    /// 受管客户端程序目录与受管版本实例。
    ManagedClients,
    /// 配置方案与自动备份。
    ConfigProfiles,
    /// SQLite 数据库及其 WAL / SHM 侧车文件。
    Database,
    /// 有效备份目录。
    Backups,
    /// 启动器状态配置文件。
    LauncherState,
    /// 数据目录中未归入上述分类的文件。
    Other,
}

/// 存储分类下的明细项（文件、目录或备份）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageItem {
    /// 展示名称（相对名称、带前缀的相对路径或备份标识）。
    pub name: String,
    /// 规范化后的完整路径。
    pub path: String,
    /// 占用字节数。
    pub size_bytes: u64,
    /// 文件数量。
    pub file_count: usize,
    /// 是否为目录。
    pub is_dir: bool,
}

/// 单个存储分类的汇总与明细。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageCategory {
    /// 分类标识。
    pub kind: StorageCategoryKind,
    /// 占用字节数。
    pub size_bytes: u64,
    /// 文件数量。
    pub file_count: usize,
    /// 分类根路径（规范化展示文本）。
    pub path: String,
    /// 展开后的明细项，按占用从大到小排列。
    pub items: Vec<StorageItem>,
}

/// 一次存储分析的完整结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageAnalysis {
    /// 全部分类占用之和（字节）。
    pub total_bytes: u64,
    /// 全部文件数量。
    pub file_count: usize,
    /// 统计完成时间（UTC RFC3339）。
    pub scanned_at: String,
    /// 按界面展示顺序排列的分类汇总。
    pub categories: Vec<StorageCategory>,
}

/// 目录树的基础统计结果。
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TreeStats {
    /// 普通文件总字节数。
    pub(super) bytes: u64,
    /// 普通文件数量。
    pub(super) files: usize,
}

impl TreeStats {
    /// 累加另一份统计结果。
    fn merge(&mut self, other: Self) {
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.files = self.files.saturating_add(other.files);
    }
}

/// 存储分析所需的路径与分类占用边界。
struct AnalysisContext {
    /// 规范化的数据根目录。
    data_canonical: PathBuf,
    /// 展示用数据根目录。
    data_display: PathBuf,
    /// 规范化的缓存根目录。
    cache_canonical: PathBuf,
    /// 展示用缓存根目录。
    cache_display: PathBuf,
    /// 展示用备份仓库目录。
    backup_display: PathBuf,
    /// 实际参与缓存统计的规范根目录。
    cache_roots: Vec<PathBuf>,
    /// 有效备份目录的规范路径。
    backup_entry_paths: Vec<PathBuf>,
    /// SQLite 主数据库与侧车文件的规范路径。
    database_paths: [PathBuf; 3],
    /// 启动器状态文件的规范路径。
    state_path: PathBuf,
    /// 配置方案、客户端程序与版本实例目录的规范路径。
    builtin_dirs: [PathBuf; 3],
    /// 全部自有路径，用于从「其他」中排除并避免重复统计。
    all_owned: Vec<PathBuf>,
}

impl AnalysisContext {
    /// 创建分析上下文并收集全部自有路径。
    fn new(
        data_root: &Path,
        cache_dir: &Path,
        backup_root: &Path,
        backups: &[BackupEntry],
    ) -> Self {
        let data_canonical = canonical_or_absolute(data_root);
        let cache_canonical = canonical_or_absolute(cache_dir);
        let backup_canonical = canonical_or_absolute(backup_root);
        let builtin_dirs = builtin_dirs(&data_canonical);
        let cache_roots = cache_scan_roots(&data_canonical, &cache_canonical, &builtin_dirs);
        let backup_entry_paths: Vec<PathBuf> = backups
            .iter()
            .map(|entry| canonical_or_absolute(&backup_canonical.join(&entry.id)))
            .collect();
        let database_paths =
            database_files(&data_canonical).map(|path| canonical_or_absolute(&path));
        let state_path =
            canonical_or_absolute(&data_canonical.join(paths::LAUNCHER_STATE_FILE_NAME));
        let mut all_owned = Vec::new();
        all_owned.extend(builtin_dirs.iter().cloned());
        all_owned.extend(cache_roots.iter().cloned());
        all_owned.extend(backup_entry_paths.iter().cloned());
        all_owned.extend(database_paths.iter().cloned());
        all_owned.push(state_path.clone());
        Self {
            data_canonical,
            data_display: data_root.to_path_buf(),
            cache_canonical,
            cache_display: cache_dir.to_path_buf(),
            backup_display: backup_root.to_path_buf(),
            cache_roots,
            backup_entry_paths,
            database_paths,
            state_path,
            builtin_dirs,
            all_owned,
        }
    }

    /// 计算扫描 `root` 时需要排除的其他分类自有路径。
    fn exclusions_for(&self, root: &Path) -> Vec<PathBuf> {
        let mut exclusions = nested_owned(root, &self.all_owned);
        if root != self.data_canonical
            && self.data_canonical.starts_with(root)
            && !exclusions.contains(&self.data_canonical)
        {
            exclusions.push(self.data_canonical.clone());
        }
        exclusions
    }

    /// 按界面顺序组装全部分类。
    fn categories(&self, backups: &[BackupEntry]) -> Vec<StorageCategory> {
        vec![
            self.cache_category(),
            self.managed_clients_category(),
            self.config_profiles_category(),
            self.database_category(),
            self.backups_category(backups),
            self.launcher_state_category(),
            self.other_category(),
        ]
    }

    /// 缓存分类；缓存根目录与数据根目录重合时按固定子目录展示。
    fn cache_category(&self) -> StorageCategory {
        if self.cache_roots.is_empty() {
            return StorageCategory {
                kind: StorageCategoryKind::Cache,
                size_bytes: 0,
                file_count: 0,
                path: paths::normalize_path_text(&self.cache_display),
                items: Vec::new(),
            };
        }
        if self.cache_canonical == self.data_canonical {
            return self.shared_cache_category();
        }
        let exclusions = self.exclusions_for(&self.cache_canonical);
        let scan = scan_tree(&ScanSpec {
            root: &self.cache_canonical,
            display_root: &self.cache_display,
            item_depth: 1,
            exclusions: &exclusions,
            name_prefix: None,
        });
        self.category_from_scan(StorageCategoryKind::Cache, &self.cache_display, scan)
    }

    /// 缓存与数据根目录重合时只统计 downloads / manifests / staging。
    fn shared_cache_category(&self) -> StorageCategory {
        let mut stats = TreeStats::default();
        let mut items = Vec::new();
        for root in &self.cache_roots {
            let exclusions = self.exclusions_for(root);
            let subtree = scan_tree(&ScanSpec {
                root,
                display_root: &self.cache_display,
                item_depth: 1,
                exclusions: &exclusions,
                name_prefix: None,
            });
            stats.merge(subtree.stats);
            let Some(name) = root.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if subtree.stats.files > 0 {
                items.push(StorageItem {
                    name: name.to_string(),
                    path: paths::normalize_path_text(&self.cache_display.join(name)),
                    size_bytes: subtree.stats.bytes,
                    file_count: subtree.stats.files,
                    is_dir: true,
                });
            }
        }
        sort_items(&mut items);
        StorageCategory {
            kind: StorageCategoryKind::Cache,
            size_bytes: stats.bytes,
            file_count: stats.files,
            path: paths::normalize_path_text(&self.cache_display),
            items,
        }
    }

    /// 受管客户端分类：程序目录按顶层分组，版本实例按客户端与版本分组。
    fn managed_clients_category(&self) -> StorageCategory {
        let mut stats = TreeStats::default();
        let mut items = Vec::new();
        let specs = [
            (&self.builtin_dirs[1], CLIENTS_DIR_NAME, 1usize),
            (&self.builtin_dirs[2], INSTANCES_DIR_NAME, 2usize),
        ];
        for (root, prefix, item_depth) in specs {
            let exclusions = self.exclusions_for(root);
            let display_root = self.data_display.join(prefix);
            let subtree = scan_tree(&ScanSpec {
                root,
                display_root: &display_root,
                item_depth,
                exclusions: &exclusions,
                name_prefix: Some(prefix),
            });
            stats.merge(subtree.stats);
            items.extend(subtree.items);
        }
        sort_items(&mut items);
        StorageCategory {
            kind: StorageCategoryKind::ManagedClients,
            size_bytes: stats.bytes,
            file_count: stats.files,
            path: paths::normalize_path_text(&self.data_display),
            items,
        }
    }

    /// 配置方案分类。
    fn config_profiles_category(&self) -> StorageCategory {
        let root = &self.builtin_dirs[0];
        let display_root = self.data_display.join(CONFIG_PROFILES_DIR_NAME);
        let exclusions = self.exclusions_for(root);
        let scan = scan_tree(&ScanSpec {
            root,
            display_root: &display_root,
            item_depth: 1,
            exclusions: &exclusions,
            name_prefix: None,
        });
        self.category_from_scan(StorageCategoryKind::ConfigProfiles, &display_root, scan)
    }

    /// SQLite 数据库分类。
    fn database_category(&self) -> StorageCategory {
        file_category(
            StorageCategoryKind::Database,
            &self.database_paths,
            &self.data_display,
        )
    }

    /// 有效备份分类。
    fn backups_category(&self, backups: &[BackupEntry]) -> StorageCategory {
        let mut size_bytes = 0u64;
        let mut file_count = 0usize;
        let mut items = Vec::with_capacity(backups.len());
        for (entry, path) in backups.iter().zip(&self.backup_entry_paths) {
            size_bytes = size_bytes.saturating_add(entry.size_bytes);
            file_count = file_count.saturating_add(entry.file_count);
            items.push(StorageItem {
                name: entry.id.clone(),
                path: paths::normalize_path_text(path),
                size_bytes: entry.size_bytes,
                file_count: entry.file_count,
                is_dir: true,
            });
        }
        sort_items(&mut items);
        StorageCategory {
            kind: StorageCategoryKind::Backups,
            size_bytes,
            file_count,
            path: paths::normalize_path_text(&self.backup_display),
            items,
        }
    }

    /// 启动器状态配置分类。
    fn launcher_state_category(&self) -> StorageCategory {
        file_category(
            StorageCategoryKind::LauncherState,
            std::slice::from_ref(&self.state_path),
            &self.data_display,
        )
    }

    /// 数据目录中未归入其他分类的文件。
    fn other_category(&self) -> StorageCategory {
        let scan = scan_tree(&ScanSpec {
            root: &self.data_canonical,
            display_root: &self.data_display,
            item_depth: 1,
            exclusions: &self.all_owned,
            name_prefix: None,
        });
        self.category_from_scan(StorageCategoryKind::Other, &self.data_display, scan)
    }

    /// 把扫描结果封装成分类汇总。
    fn category_from_scan(
        &self,
        kind: StorageCategoryKind,
        display_root: &Path,
        scan: ScannedTree,
    ) -> StorageCategory {
        StorageCategory {
            kind,
            size_bytes: scan.stats.bytes,
            file_count: scan.stats.files,
            path: paths::normalize_path_text(display_root),
            items: scan.items,
        }
    }
}

/// 分析启动器数据目录、缓存目录与备份仓库的占用构成。
pub(super) fn build_analysis(
    data_root: &Path,
    cache_dir: &Path,
    backup_root: &Path,
    backups: &[BackupEntry],
) -> StorageAnalysis {
    let context = AnalysisContext::new(data_root, cache_dir, backup_root, backups);
    let categories = context.categories(backups);
    let total_bytes = categories.iter().fold(0u64, |sum, category| {
        sum.saturating_add(category.size_bytes)
    });
    let file_count = categories.iter().fold(0usize, |sum, category| {
        sum.saturating_add(category.file_count)
    });
    let scanned_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    StorageAnalysis {
        total_bytes,
        file_count,
        scanned_at,
        categories,
    }
}

/// 返回规范化的配置方案、客户端程序与版本实例目录。
fn builtin_dirs(data_root: &Path) -> [PathBuf; 3] {
    [
        CONFIG_PROFILES_DIR_NAME,
        CLIENTS_DIR_NAME,
        INSTANCES_DIR_NAME,
    ]
    .map(|name| canonical_or_absolute(&data_root.join(name)))
}

/// 返回缓存扫描路径：与数据根目录重合时只扫描固定子目录；命中内置分类目录时让内置分类独占。
fn cache_scan_roots(
    data_root: &Path,
    cache_root: &Path,
    builtin_dirs: &[PathBuf; 3],
) -> Vec<PathBuf> {
    if cache_root == data_root {
        return CACHE_SUBDIRS
            .iter()
            .map(|name| canonical_or_absolute(&data_root.join(name)))
            .collect();
    }
    if builtin_dirs.iter().any(|dir| cache_root.starts_with(dir)) {
        return Vec::new();
    }
    vec![cache_root.to_path_buf()]
}

/// 组装由固定文件构成的分类（数据库或启动器配置）。
fn file_category(
    kind: StorageCategoryKind,
    canonical_files: &[PathBuf],
    display_data_root: &Path,
) -> StorageCategory {
    let mut size_bytes = 0u64;
    let mut file_count = 0usize;
    let mut items = Vec::new();
    for path in canonical_files {
        let Ok(metadata) = fs::metadata(path) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let size = metadata.len();
        size_bytes = size_bytes.saturating_add(size);
        file_count = file_count.saturating_add(1);
        items.push(StorageItem {
            name: name.to_string(),
            path: paths::normalize_path_text(&display_data_root.join(name)),
            size_bytes: size,
            file_count: 1,
            is_dir: false,
        });
    }
    sort_items(&mut items);
    StorageCategory {
        kind,
        size_bytes,
        file_count,
        path: paths::normalize_path_text(display_data_root),
        items,
    }
}

/// 计算 SQLite 主数据库与 `-wal` / `-shm` 侧车文件路径。
fn database_files(data_root: &Path) -> [PathBuf; 3] {
    let database = data_root.join(paths::DATABASE_FILE_NAME);
    let wal = append_suffix(&database, WAL_SUFFIX);
    let shm = append_suffix(&database, SHM_SUFFIX);
    [database, wal, shm]
}

/// 在路径末尾追加后缀。
fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::BackupEntry;

    fn write_file(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().expect("应有父目录")).expect("创建测试目录");
        fs::write(path, bytes).expect("写入测试文件");
    }

    fn category(analysis: &StorageAnalysis, kind: StorageCategoryKind) -> &StorageCategory {
        let found = analysis
            .categories
            .iter()
            .find(|category| category.kind == kind);
        found.expect("应包含存储分类")
    }

    fn item_names(category: &StorageCategory) -> Vec<&str> {
        let mut names = Vec::new();
        for item in &category.items {
            names.push(item.name.as_str());
        }
        names
    }

    fn backup_entry(id: &str, size_bytes: u64) -> BackupEntry {
        BackupEntry {
            id: id.to_string(),
            created_at: String::new(),
            size_bytes,
            file_count: 1,
            has_launcher_state: false,
            has_config_profiles: false,
        }
    }

    fn analyze_into(data_root: &Path, dir: &Path, backups: &[BackupEntry]) -> StorageAnalysis {
        build_analysis(data_root, &dir.join("cache"), &dir.join("backups"), backups)
    }

    #[test]
    fn shared_cache_items_are_sorted_by_size() {
        let dir = tempfile::tempdir().expect("临时目录");
        let data_root = dir.path().join("data");
        write_file(&data_root.join("downloads/pkg.zip"), &[1u8; 100]);
        write_file(&data_root.join("manifests/list.json"), &[2u8; 500]);
        write_file(&data_root.join("staging/tmp.bin"), &[3u8; 200]);
        let analysis = build_analysis(&data_root, &data_root, &data_root.join("backups"), &[]);
        let cache = category(&analysis, StorageCategoryKind::Cache);
        assert_eq!(item_names(cache), ["manifests", "staging", "downloads"]);
    }

    #[test]
    fn backup_items_are_sorted_by_size() {
        let dir = tempfile::tempdir().expect("临时目录");
        let data_root = dir.path().join("data");
        fs::create_dir_all(&data_root).expect("创建数据目录");
        let entries = [
            backup_entry("backup-small", 100),
            backup_entry("backup-large", 900),
        ];
        let analysis = analyze_into(&data_root, dir.path(), &entries);
        let backups = category(&analysis, StorageCategoryKind::Backups);
        assert_eq!(item_names(backups), ["backup-large", "backup-small"]);
    }

    #[test]
    fn database_items_are_sorted_by_size() {
        let dir = tempfile::tempdir().expect("临时目录");
        let data_root = dir.path().join("data");
        let files = database_files(&data_root);
        write_file(&files[0], &[1u8; 100]);
        write_file(&files[1], &[2u8; 500]);
        write_file(&files[2], &[3u8; 200]);
        let analysis = analyze_into(&data_root, dir.path(), &[]);
        let database = category(&analysis, StorageCategoryKind::Database);
        assert_eq!(
            item_names(database),
            [
                "ddnet-launcher.sqlite-wal",
                "ddnet-launcher.sqlite-shm",
                "ddnet-launcher.sqlite"
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn case_variant_builtin_dir_is_excluded_from_other() {
        let dir = tempfile::tempdir().expect("临时目录");
        let data_root = dir.path().join("DataRoot");
        write_file(&data_root.join("Clients/ddnet/DDNet.exe"), &[1u8; 1024]);
        write_file(&data_root.join("other.bin"), &[2u8; 64]);
        let analysis = analyze_into(&data_root, dir.path(), &[]);
        let clients = category(&analysis, StorageCategoryKind::ManagedClients);
        assert_eq!(clients.size_bytes, 1024);
        let other = category(&analysis, StorageCategoryKind::Other);
        assert_eq!(other.size_bytes, 64);
        assert!(!other
            .items
            .iter()
            .any(|item| item.name.eq_ignore_ascii_case("clients")));
    }
}
