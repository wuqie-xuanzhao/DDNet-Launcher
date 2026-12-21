//! ntfs-search —— 跨平台文件搜索，Windows 上读 NTFS $MFT / USN，其他平台走 walkdir。
//!
//! ## 设计原则
//!
//! - **只读**：所有句柄 `GENERIC_READ`，与 Listary / Everything / chkdsk 完美共存。
//! - **跨平台统一 API**：`find_files` 单一入口，crate 自动按平台/权限选 backend。
//! - **谓词闭包匹配**：调用方决定匹配规则，crate 零依赖匹配库。
//! - **可取消 + 进度回调**：`CancellationToken` + `ProgressSink` trait，与其他模块的
//!   异步任务模式对称。
//!
//! Windows 上按权限与可用性自动选择 `$MFT` 原始记录、USN 枚举或 WalkDir 回退；
//! 其他平台使用 WalkDir。

mod backend;
mod error;
mod find;
mod inspect;
mod matcher;
mod options;
mod pe;
mod rebuild_paths;

/// 扫描错误类型。
pub use crate::error::ScanError;
/// 文件搜索入口。
pub use crate::find::find_files;
/// 文件元数据与版本信息查询入口。
pub use crate::inspect::{inspect, inspect_many, InspectOutcome};
/// 文件名匹配器。
pub use crate::matcher::Matcher;
/// 扫描选项与结果数据结构。
pub use crate::options::{
    BackendKind, FileAttributes, FileEntry, InspectFields, InspectedEntry, NtfsScanOptions,
    ProgressEvent, ScanLimitKind, VersionInfo,
};
/// PE 版本信息解析入口。
pub use crate::pe::{parse_version_info_from_bytes, read_version_info};

use std::sync::Arc;

/// 进度回调 trait。调用方实现后在 `find_files` 内部接收扫描事件。
///
/// 实现需要 `Send + Sync` 因为多盘 backend 会并发触发事件。
/// 推荐实现内部用 `Mutex<State>` 或原子操作维护可观察状态。
pub trait ProgressSink: Send + Sync {
    fn emit(&self, event: ProgressEvent);
}

/// 默认空实现，调用方不需要进度时用。零开销。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopSink;

impl ProgressSink for NoopSink {
    #[inline]
    fn emit(&self, _: ProgressEvent) {}
}

/// 把闭包快速包成 ProgressSink，常用于测试与简单场景。
pub fn sink_from<F>(f: F) -> Arc<dyn ProgressSink>
where
    F: Fn(ProgressEvent) + Send + Sync + 'static,
{
    struct ClosureSink<F>(F);
    impl<F> ProgressSink for ClosureSink<F>
    where
        F: Fn(ProgressEvent) + Send + Sync,
    {
        #[inline]
        fn emit(&self, event: ProgressEvent) {
            (self.0)(event);
        }
    }
    Arc::new(ClosureSink(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_sink_does_not_panic() {
        let sink = NoopSink;
        sink.emit(ProgressEvent::EntriesFound { found: 0 });
        sink.emit(ProgressEvent::DriveCompleted {
            root: std::path::PathBuf::from("C:\\"),
            scanned: 0,
            found: 0,
        });
    }

    #[test]
    fn closure_sink_invokes_callback() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let counter = Arc::new(AtomicUsize::new(0));
        let counter_for_closure = Arc::clone(&counter);
        let sink = sink_from(move |_| {
            counter_for_closure.fetch_add(1, Ordering::Relaxed);
        });
        sink.emit(ProgressEvent::EntriesFound { found: 1 });
        sink.emit(ProgressEvent::EntriesFound { found: 2 });
        assert_eq!(counter.load(Ordering::Relaxed), 2);
    }
}
