//! 后端 worker 线程、事件发送与请求分派入口。

use crate::error::ManagerError;
use crate::paths;
use crate::service::Backend;
use std::sync::mpsc::{self, Receiver, Sender};

use super::profiles::build_snapshot;
use super::{dispatch, BackendEvent, BackendRequest};

/// 启动后台 worker，返回请求发送端与事件接收端。
pub(crate) fn spawn_backend_worker() -> (Sender<BackendRequest>, Receiver<BackendEvent>) {
    let (request_tx, request_rx) = mpsc::channel::<BackendRequest>();
    let (event_tx, event_rx) = mpsc::channel::<BackendEvent>();
    let spawn_result = std::thread::Builder::new()
        .name("ddnet-backend".to_string())
        .spawn(move || run_worker(request_rx, event_tx));
    if let Err(error) = spawn_result {
        log::error!("failed to spawn backend worker thread: {error}");
    }
    (request_tx, event_rx)
}

/// 后台线程入口：构建 tokio runtime 并循环分派请求。
fn run_worker(request_rx: Receiver<BackendRequest>, out: Sender<BackendEvent>) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = out.send(BackendEvent::Fatal(format!("无法创建后台运行时：{error}")));
            return;
        }
    };
    let data_root = paths::data_root();
    let cache_root = paths::cache_root();
    let backend = match Backend::open(&data_root, &cache_root) {
        Ok(backend) => backend,
        Err(error) => {
            let _ = out.send(BackendEvent::Fatal(format!(
                "无法打开客户端数据库：{error}"
            )));
            return;
        }
    };
    {
        let backend_resume = backend.clone();
        runtime.spawn(async move {
            backend_resume.resume_running_play_sessions();
        });
    }
    // 实时事件转发任务：broadcast -> 标准库 mpsc。
    {
        let backend_events = backend.clone();
        let out_events = out.clone();
        runtime.spawn(async move {
            let mut receiver = backend_events.subscribe();
            loop {
                match receiver.recv().await {
                    Ok(event) => {
                        if out_events.send(BackendEvent::App(event)).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        let _ = out_events.send(BackendEvent::OperationFailed {
                            message: format!("后端事件过快，丢弃了 {skipped} 条旧进度。"),
                        });
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
    // 初始快照。
    if out
        .send(BackendEvent::Snapshot(Box::new(build_snapshot(&backend))))
        .is_err()
    {
        return;
    }
    while let Ok(request) = request_rx.recv() {
        dispatch(&runtime, &backend, &out, request);
    }
}

/// 发送事件，忽略 UI 已关闭的情况。
pub(crate) fn send(out: &Sender<BackendEvent>, event: BackendEvent) {
    let _ = out.send(event);
}

/// 构造错误提示文案。
pub(crate) fn error_text(error: &ManagerError) -> String {
    error.to_string()
}
