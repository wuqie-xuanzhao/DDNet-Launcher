//! Linux locate/mlocate/plocate backend —— 可选加速 provider。
//!
//! 调用系统 `locate` 命令查询 updatedb 维护的文件索引数据库。
//! 优点：秒级返回（预构建索引）；缺点：数据库可能过期（默认 daily update）。
//!
//! ## 设计原则
//!
//! - **可选加速**：locate 命令不存在或执行失败时，fallback 到 Walkdir。
//! - **不硬依赖**：即使 locate 可用，也允许调用方强制 Walkdir（如需要实时数据）。
//! - **安全过滤**：locate 返回的全路径需经过 matcher 二次过滤，避免误匹配。

use crate::error::ScanError;
use crate::options::{BackendKind, FileEntry, NtfsScanOptions, ProgressEvent};
use crate::ProgressSink;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// locate backend 实现。
pub struct LocateBackend;

impl LocateBackend {
    /// 探测 locate 命令是否可用。
    ///
    /// 尝试执行 `locate --version`，成功返回 true。
    pub fn is_available() -> bool {
        // 尝试 locate/mlocate/plocate 三种常见命令名
        for cmd in ["locate", "mlocate", "plocate"] {
            if Command::new(cmd).arg("--version").output().is_ok() {
                return true;
            }
        }
        false
    }

    /// 执行 locate 查询，返回匹配路径列表。
    ///
    /// 使用 `locate -i` 进行大小写不敏感搜索，匹配器二次过滤确保精确。
    fn run_locate(pattern: &str) -> Result<Vec<PathBuf>, ScanError> {
        // 尝试 locate/mlocate/plocate
        let output = Command::new("locate")
            .args(["-i", pattern])
            .output()
            .or_else(|_| Command::new("mlocate").args(["-i", pattern]).output())
            .or_else(|_| Command::new("plocate").args(["-i", pattern]).output())
            .map_err(|e| ScanError::Internal(format!("locate command failed: {e}")))?;

        if !output.status.success() {
            return Err(ScanError::Internal(format!(
                "locate returned non-zero: {}",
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
impl super::Backend for LocateBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Locate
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
            backend: BackendKind::Locate,
        });

        // 使用多个候选搜索词覆盖常见客户端名称
        // Matcher 是闭包，无法直接提取匹配规则；使用广谱搜索 + matcher 二次过滤
        let patterns = ["DDNet", "QmClient", "TaterClient", "ddnet"];
        let mut all_paths: Vec<PathBuf> = Vec::new();

        for pattern in patterns {
            if cancel.is_cancelled() {
                return Err(ScanError::Cancelled);
            }
            if let Ok(paths) = Self::run_locate(pattern) {
                for path in paths {
                    if !all_paths.contains(&path) {
                        all_paths.push(path);
                    }
                }
            }
            // locate 失败不中断，继续尝试其他 pattern
        }

        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        // 二次过滤：只保留在 root 下且匹配 matcher 的路径
        let matcher: &dyn Fn(&str) -> bool = opts.matcher.as_ref();
        let mut entries: Vec<FileEntry> = Vec::new();

        for path in all_paths {
            if cancel.is_cancelled() {
                break;
            }

            // 检查路径是否在 root 下
            if !path.starts_with(root) {
                continue;
            }

            // matcher 过滤
            let file_name = path.file_name().and_then(|n| n.to_str());
            if let Some(name) = file_name {
                if matcher(name) {
                    let Ok(meta) = std::fs::metadata(&path) else {
                        continue;
                    };
                    let mut entry = FileEntry::from_metadata(path, &meta);
                    entry.backend = BackendKind::Locate;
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
