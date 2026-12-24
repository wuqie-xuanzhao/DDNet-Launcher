//! 后端到 UI 的事件定义与广播总线。
//!
//! UI 在引擎线程启动一个订阅任务接收事件，后端视频/下载/扫描任务在 tokio
//! 工作线程中发送事件，不直接触碰信号量。

use crate::models::{ClientInstallation, DownloadJob};
use tokio::sync::broadcast;

/// 扫描业务阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanPhase {
    /// 扫描任务已接收，正在准备常见目录。
    Started,
    /// 正在扫描常见安装位置。
    Scanning,
}

/// 扫描阶段事件。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScanPhaseEvent {
    /// 进入新扫描阶段。
    PhaseStarted {
        /// 新阶段。
        phase: ScanPhase,
    },
}

/// 扫描进度事件：扫描阶段切换或常见目录扫描进度。
#[derive(Debug, Clone)]
pub enum ScanProgress {
    /// 业务层阶段切换事件。
    Phase(ScanPhaseEvent),
    /// 开始扫描一个常见目录。
    DirectoryStarted {
        /// 待扫描目录。
        root: std::path::PathBuf,
    },
    /// 累计候选数更新。
    FoundChanged {
        /// 当前累计命中的可执行文件数。
        found: usize,
    },
    /// 一个目录扫描完成。
    DirectoryCompleted {
        /// 完成的目录。
        root: std::path::PathBuf,
        /// 该目录下访问的条目数。
        scanned: usize,
        /// 当前累计候选数。
        found: usize,
    },
    /// 跳过一个目录。
    DirectorySkipped {
        /// 被跳过的目录。
        root: std::path::PathBuf,
        /// 跳过原因。
        reason: String,
    },
}

/// 首次下载/准备客户端阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrepareStage {
    /// 查询最新版本与校验信息。
    QueryRelease,
    /// 下载安装包。
    Download,
    /// 校验安装包。
    Verify,
    /// 解压安装包。
    Extract,
    /// 写入注册表并校验目录。
    Finalize,
    /// 已结束（成功、失败或取消）。
    Finished,
}

/// 首次下载/准备客户端进度。
#[derive(Debug, Clone)]
pub struct PrepareProgress {
    /// 当前阶段。
    pub stage: PrepareStage,
    /// 0..1 的真实阶段进度（不包含虚假平滑值）。
    pub progress: f32,
    /// 面向用户的一句状态文案。
    pub detail: String,
    /// 任务是否已结束。
    pub done: bool,
    /// 用户是否取消。
    pub canceled: bool,
    /// 失败信息。
    pub error: Option<String>,
    /// 成功后的客户端安装记录。
    pub client: Option<ClientInstallation>,
}

/// 官方历史版本安装进度。
#[derive(Debug, Clone)]
pub struct OfficialInstallProgress {
    /// 客户端标识。
    pub client_id: String,
    /// 目标版本号。
    pub version: String,
    /// 阶段进度明细。
    pub progress: PrepareProgress,
}

/// 后端推送的应用事件。
#[derive(Debug, Clone)]
pub enum AppEvent {
    /// 客户端扫描进度。
    ScanProgress(ScanProgress),
    /// 下载任务进度更新。
    DownloadProgress(DownloadJob),
    /// 下载并校验完成，等待安装。
    DownloadCompleted(DownloadJob),
    /// 下载或校验失败。
    DownloadFailed(DownloadJob),
    /// 校验阶段字节进度。
    VerifyProgress {
        /// 所属客户端安装记录 ID。
        client_installation_id: String,
        /// 已读取字节。
        bytes_read: u64,
        /// 文件总字节。
        total: u64,
    },
    /// 开始安装，状态已切到 Installing。
    InstallProgress(String),
    /// 安装完成。
    InstallCompleted(DownloadJob),
    /// 安装失败。
    InstallFailed(DownloadJob),
    /// 首次下载/准备客户端进度。
    PrepareProgress(Box<PrepareProgress>),
    /// 官方历史版本下载与安装进度。
    OfficialInstallProgress(Box<OfficialInstallProgress>),
    /// 被启动的客户端进程已退出。
    ClientExited {
        /// 对应安装记录 ID（未知时为 `None`）。
        client_installation_id: Option<String>,
    },
    /// 游玩会话开始或计时状态发生变化，UI 应刷新快照。
    PlaytimeChanged,
}

/// 应用事件广播总线。
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    /// 创建容量为 256 条的事件总线。
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self { tx }
    }

    /// 订阅事件。
    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.tx.subscribe()
    }

    /// 广播一条事件；没有订阅者时静默丢弃。
    pub fn emit(&self, event: AppEvent) {
        let _ = self.tx.send(event);
    }
}
