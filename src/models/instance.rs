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
