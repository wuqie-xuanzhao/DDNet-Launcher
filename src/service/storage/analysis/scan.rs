//! 存储分析的目录扫描与分组明细辅助。

use super::{StorageItem, TreeStats};
use crate::paths;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// 存储分析扫描的最大目录深度。
const ANALYSIS_MAX_DEPTH: usize = 16;

/// 一次目录扫描的统计与分组明细。
#[derive(Default)]
pub(super) struct ScannedTree {
    /// 扫描范围内的总统计。
    pub(super) stats: TreeStats,
    /// 按指定深度分组的明细项。
    pub(super) items: Vec<StorageItem>,
}

/// 目录扫描参数。
pub(super) struct ScanSpec<'a> {
    /// 用于遍历的规范路径根目录。
    pub(super) root: &'a Path,
    /// 用于展示的原始路径根目录。
    pub(super) display_root: &'a Path,
    /// 明细分组深度（1 表示按顶层条目分组）。
    pub(super) item_depth: usize,
    /// 不纳入本次扫描的规范路径。
    pub(super) exclusions: &'a [PathBuf],
    /// 明细名称前缀（如 `instances`）。
    pub(super) name_prefix: Option<&'a str>,
}

/// 明细分组的临时累加器。
struct Group {
    relative: PathBuf,
    stats: TreeStats,
}

/// 统计目录树内普通文件的字节数与数量（限制深度，错误条目忽略）。
pub(crate) fn tree_stats(root: &Path) -> TreeStats {
    if !root.is_dir() {
        return TreeStats::default();
    }
    let mut stats = TreeStats::default();
    for entry in WalkDir::new(root)
        .max_depth(ANALYSIS_MAX_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        stats.bytes = stats.bytes.saturating_add(size);
        stats.files = stats.files.saturating_add(1);
    }
    stats
}

/// 返回位于 `root` 内部（不含 `root` 本身）的排除路径。
pub(super) fn nested_owned(root: &Path, owned: &[PathBuf]) -> Vec<PathBuf> {
    owned
        .iter()
        .filter(|path| path.as_path() != root && path.starts_with(root))
        .cloned()
        .collect()
}

/// 将路径规范化为绝对路径，用于跨表示形式比较。
pub(super) fn canonical_or_absolute(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// 遍历目录并按指定深度分组生成明细与统计。
pub(super) fn scan_tree(spec: &ScanSpec<'_>) -> ScannedTree {
    if !spec.root.is_dir() {
        return ScannedTree::default();
    }
    let walker = WalkDir::new(spec.root)
        .max_depth(ANALYSIS_MAX_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !is_excluded(entry.path(), spec.exclusions));
    let mut stats = TreeStats::default();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for entry in walker.filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        stats.bytes = stats.bytes.saturating_add(size);
        stats.files = stats.files.saturating_add(1);
        let Ok(relative) = entry.path().strip_prefix(spec.root) else {
            continue;
        };
        let (key, group_relative) = item_key(relative, spec.item_depth);
        let group = groups.entry(key).or_insert_with(|| Group {
            relative: group_relative,
            stats: TreeStats::default(),
        });
        group.stats.bytes = group.stats.bytes.saturating_add(size);
        group.stats.files = group.stats.files.saturating_add(1);
    }
    let mut items: Vec<StorageItem> = groups
        .into_iter()
        .map(|(key, group)| build_item(spec, key, group))
        .collect();
    sort_items(&mut items);
    ScannedTree { stats, items }
}

/// 把文件相对路径按指定深度截取为分组键与相对目录。
fn item_key(relative: &Path, depth: usize) -> (String, PathBuf) {
    let mut key = PathBuf::new();
    let mut parts = Vec::new();
    for component in relative.components().take(depth.max(1)) {
        key.push(component.as_os_str());
        parts.push(component.as_os_str().to_string_lossy().into_owned());
    }
    (parts.join("/"), key)
}

/// 把分组累加器转换为界面明细项。
fn build_item(spec: &ScanSpec<'_>, key: String, group: Group) -> StorageItem {
    let is_dir = spec.root.join(&group.relative).is_dir();
    let display_path = spec.display_root.join(&group.relative);
    let name = match spec.name_prefix {
        Some(prefix) => format!("{prefix}/{key}"),
        None => key,
    };
    StorageItem {
        name,
        path: paths::normalize_path_text(&display_path),
        size_bytes: group.stats.bytes,
        file_count: group.stats.files,
        is_dir,
    }
}

/// 判断路径是否命中排除列表。
fn is_excluded(path: &Path, exclusions: &[PathBuf]) -> bool {
    exclusions.iter().any(|excluded| path == excluded)
}

/// 按占用从大到小排序明细项，同大小按名称排序。
pub(super) fn sort_items(items: &mut [StorageItem]) {
    items.sort_by(|left, right| {
        right
            .size_bytes
            .cmp(&left.size_bytes)
            .then_with(|| left.name.cmp(&right.name))
    });
}
