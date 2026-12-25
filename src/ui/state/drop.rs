//! 客户端管理页的本地文件拖拽导入入口。

use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::{ToastTone, UiCtx};
use nsh_core::element::FileDropEvent;
use std::path::PathBuf;

/// 一次拖拽最多处理的路径数量，避免误拖目录树产生大量任务。
const MAX_DROPPED_PATHS: usize = 8;

impl UiCtx {
    /// 处理拖入窗口的本地文件或目录，逐个交给后端识别并导入。
    pub fn handle_dropped_files(&self, event: &FileDropEvent) {
        let mut paths: Vec<PathBuf> = event
            .uris
            .iter()
            .filter_map(|uri| nsh_core::access::file_url_path(uri))
            .collect();
        if paths.is_empty() {
            let message = if event.links.is_empty() && event.files.is_empty() {
                "未识别到本地文件路径。请拖入客户端目录或客户端可执行文件。"
            } else {
                "请拖入本地客户端目录或可执行文件；暂不支持网页链接或内存中的文件。"
            };
            self.notify(ToastTone::Info, message.to_string());
            return;
        }
        if paths.len() > MAX_DROPPED_PATHS {
            paths.truncate(MAX_DROPPED_PATHS);
            self.notify(
                ToastTone::Info,
                format!("一次最多导入 {MAX_DROPPED_PATHS} 个项目，已忽略其余。"),
            );
        }
        for path in paths {
            let path = path.to_string_lossy().to_string();
            if !self.request(BackendRequest::ImportDroppedClient { path }) {
                break;
            }
        }
    }
}
