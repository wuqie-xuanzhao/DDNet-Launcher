//! macOS mdfind (Spotlight) backend —— 可选加速 provider。
//!
//! 调用系统 `mdfind` 命令查询 Spotlight 维护的文件索引。
//! 优点：实时更新（文件创建后立即索引）；缺点：首次查询可能慢（冷启动）。
//!
//! ## 设计原则
//!
//! - **可选加速**：mdfind 命令不存在或执行失败时，fallback 到 Walkdir。
//! - **不硬依赖**：即使 mdfind 可用，也允许调用方强制 Walkdir。
//! - **安全过滤**：mdfind 返回的路径需经过 matcher 二次过滤。

use crate::error::ScanError;
use crate::options::{BackendKind, FileEntry, NtfsScanOptions, ProgressEvent};
use crate::ProgressSink;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// mdfind backend 实现。
pub struct MdfindBackend;

impl MdfindBackend {
    /// 探测 mdfind 命令是否可用。
    ///
    /// macOS 上 mdfind 是系统自带命令，理论上永远可用。
    pub fn is_available() -> bool {
        Command::new("mdfind").arg("-version").output().is_ok()
    }

    /// 执行 mdfind 查询，返回匹配路径列表。
    ///
    /// 使用 `mdfind -name` 进行文件名搜索。
    fn run_mdfind(pattern: &str, root: &Path) -> Result<Vec<PathBuf>, ScanError> {
        let output = Command::new("mdfind")
            .args(["-name", pattern])
            .arg("-onlyin")
            .arg(root)
            .output()
            .map_err(|e| ScanError::Internal(format!("mdfind command failed: {e}")))?;

        if !output.status.success() {
            return Err(ScanError::Internal(format!(
                "mdfind returned non-zero: {}",
                output.status
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let paths: Vec<PathBuf> = stdout
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect();

        Ok(paths)
    }
}

#[async_trait]
impl super::Backend for MdfindBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mdfind
    }

    async fn scan_root(
        &self,
        root: &Path,
        opts: &NtfsScanOptions,
        progress: Arc<dyn ProgressSink>,
        cancel: CancellationToken,
    ) -> Result<Vec<FileEntry>, ScanError> {
        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        progress.emit(ProgressEvent::DriveStarted {
            root: root.to_path_buf(),
            backend: BackendKind::Mdfind,
        });

        // 使用多个候选搜索词覆盖常见客户端名称
        // Matcher 是闭包，无法直接提取匹配规则；使用广谱搜索 + matcher 二次过滤
        let patterns = ["DDNet", "QmClient", "TaterClient", "ddnet"];
        let mut all_paths: Vec<PathBuf> = Vec::new();

        for pattern in patterns {
            if cancel.is_cancelled() {
                return Err(ScanError::Cancelled);
            }
            if let Ok(paths) = Self::run_mdfind(pattern, root) {
                for path in paths {
                    if !all_paths.contains(&path) {
                        all_paths.push(path);
                    }
                }
            }
            // mdfind 失败不中断，继续尝试其他 pattern
        }

        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        // 二次过滤：matcher 精确匹配
        let matcher: &dyn Fn(&str) -> bool = opts.matcher.as_ref();
        let mut entries: Vec<FileEntry> = Vec::new();

        for path in all_paths {
            if cancel.is_cancelled() {
                break;
            }

            let file_name = path.file_name().and_then(|n| n.to_str());
            if let Some(name) = file_name {
                if matcher(name) {
                    let Ok(meta) = std::fs::metadata(&path) else {
                        continue;
                    };
                    let mut entry = FileEntry::from_metadata(path, &meta);
                    entry.backend = BackendKind::Mdfind;
                    entries.push(entry);

                    if let Some(max) = opts.max_results {
                        if entries.len() >= max {
                            break;
                        }
                    }
                }
            }
        }

        progress.emit(ProgressEvent::EntriesFound {
            found: entries.len(),
        });
        progress.emit(ProgressEvent::DriveCompleted {
            root: root.to_path_buf(),
            scanned: all_paths.len(),
            found: entries.len(),
        });

        Ok(entries)
    }
}
