//! 启动器自更新结果的 UI 视图模型。

/// 启动器自更新结果视图模型。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AppUpdateUi {
    /// 当前版本。
    pub current_version: String,
    /// 最新版本。
    pub latest_version: String,
    /// 是否有更新。
    pub has_update: bool,
    /// 发布页地址。
    pub release_url: String,
    /// 更新说明。
    pub release_notes: Option<String>,
    /// 当前自更新事务阶段。
    pub phase: crate::app_update::AppUpdatePhase,
    /// 当前安装形态（安装版 / 便携版）。
    pub install_mode: crate::app_update::LaunchInstallMode,
    /// 目标资产类型。
    pub asset_kind: Option<crate::app_update::LauncherAssetKind>,
    /// 目标资产文件名。
    pub asset_name: Option<String>,
    /// 目标资产大小。
    pub expected_size: Option<u64>,
    /// 已下载字节数。
    pub downloaded_bytes: u64,
    /// 最近一次失败原因。
    pub error: Option<String>,
}
