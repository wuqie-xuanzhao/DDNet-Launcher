//! 版本实例的用户配置与更新策略枚举。

use serde::{Deserialize, Serialize};

/// 表示客户端实例的用户配置目录隔离模式。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientProfileMode {
    /// 使用客户端默认的全局用户目录（例如 `%APPDATA%\DDNet` / `%APPDATA%\Teeworlds`）。
    #[default]
    Shared,
    /// 使用该版本实例独占的 profile 目录。
    Isolated,
}

/// 表示客户端版本实例的文件更新策略。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientUpdatePolicy {
    /// 外部、Steam 或手动登记的目录，启动器不自动改动其程序文件。
    #[default]
    External,
    /// 受管实例，发现新版本时仅提示用户确认后再更新。
    Notify,
}

/// 某客户端更新检查的触发策略。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCheckPolicy {
    /// 启动器启动时自动检查（默认）。
    #[default]
    OnStartup,
    /// 按计划周期检查（当前在进入更新页时也允许刷新）。
    Scheduled,
    /// 仅用户手动点击检查。
    Manual,
}

/// 某客户端发现新版本后的下载策略。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateDownloadPolicy {
    /// 自动在后台下载并校验（默认）。
    #[default]
    Automatic,
    /// 询问用户后下载。
    Ask,
    /// 从不下载。
    Never,
}

/// 某客户端更新下载完成后的安装策略。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateInstallPolicy {
    /// 下载校验完成后提示用户确认安装（默认）。
    #[default]
    Prompt,
    /// 客户端退出后自动安装（仅受管实例）。
    OnExit,
    /// 下载校验完成后自动安装（仅受管实例，不静默重启运行中的客户端）。
    Silent,
    /// 只提示有新版本，不下载也不安装。
    NotifyOnly,
}

/// 单个客户端实例的自动更新策略。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ClientAutoUpdatePolicy {
    /// 检查策略。
    #[serde(default)]
    pub check: UpdateCheckPolicy,
    /// 下载策略。
    #[serde(default)]
    pub download: UpdateDownloadPolicy,
    /// 安装策略。
    #[serde(default)]
    pub install: UpdateInstallPolicy,
    /// 用户选择跳过的版本；匹配到时不再提示该版本。
    #[serde(default)]
    pub skipped_version: Option<String>,
    /// 用户锁定保留的当前版本；存在时抑制向其他版本自动升级。
    #[serde(default)]
    pub pinned_version: Option<String>,
}

/// 表示客户端启动时注入的环境变量。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LaunchEnvVar {
    /// 环境变量名。
    pub key: String,
    /// 环境变量值。
    pub value: String,
}

/// 表示每个安装实例的可选高级启动设置。
///
/// 参数以数组保存，避免 Windows 路径空格与引号解析歧义；`session_config_script`
/// 映射为 `-f <绝对路径.cfg>`，用于临时使用某份配置脚本。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LaunchOptions {
    /// 额外命令行参数（按顺序传递）。
    #[serde(default)]
    pub arguments: Vec<String>,
    /// 额外环境变量（仅作用于客户端进程）。
    #[serde(default)]
    pub environment: Vec<LaunchEnvVar>,
    /// 可选工作目录；为空时使用安装目录。
    #[serde(default)]
    pub working_dir: Option<String>,
    /// 可选本次启动配置脚本；非空时启动参数追加 `-f <路径>`，且退出后不回写活动方案。
    #[serde(default)]
    pub session_config_script: Option<String>,
    /// 本次临时脚本会话退出后恢复启动前配置快照并同步活动方案。
    #[serde(default)]
    pub restore_snapshot_after_exit: bool,
}
