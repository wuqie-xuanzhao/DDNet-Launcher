//! 后端桥接共享的数据模型：界面快照与客户端写入来源。

use crate::models::playtime::PlaytimeHistory;
use crate::models::{
    AppSettings, ClientInstallation, ConfigBackupEntry, ConfigProfile, DownloadJobRecovery,
    InstallHistoryRecord,
};

/// UI 持有的完整快照，用于一次刷新所有列表。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AppSnapshot {
    /// 全部客户端安装记录。
    pub clients: Vec<ClientInstallation>,
    /// 默认客户端。
    pub default_client: Option<ClientInstallation>,
    /// 应用设置。
    pub settings: AppSettings,
    /// 全部安装历史（按完成时间倒序）。
    pub history: Vec<InstallHistoryRecord>,
    /// 可恢复的下载任务摘要。
    pub recoveries: Vec<DownloadJobRecovery>,
    /// 默认客户端当前是否正在运行。
    pub default_running: bool,
    /// 首页游玩历史聚合数据。
    pub playtime: PlaytimeHistory,
    /// 配置方案（账号式配置档案）列表。
    pub config_profiles: Vec<ConfigProfile>,
    /// 自动配置备份列表（按时间倒序汇总）。
    pub config_backups: Vec<ConfigBackupEntry>,
    /// 各客户端解析出的真实配置根路径（client_id, 路径）。
    pub config_roots: Vec<(String, String)>,
}

/// `UpsertClient` 请求来源，用于结果返回后决定关闭弹窗还是推进引导。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpsertClientTarget {
    /// 客户端管理页的“添加客户端”弹窗。
    AddDialog,
    /// 首次引导的 Locate 页。
    Locate,
}
