//! 配置方案敏感操作确认模型。

/// 配置方案导出、机器本地文件应用或恢复的确认请求。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConfigConfirm {
    /// 导出包含明文凭据或内容的配置方案。
    Export {
        /// 配置方案 ID。
        profile_id: String,
        /// 配置方案显示名。
        display_name: String,
    },
    /// 应用包含机器本地标识（`voice_machine_id.txt`）的配置方案。
    ApplyMachineLocal {
        /// 配置方案 ID。
        profile_id: String,
        /// 配置方案显示名。
        display_name: String,
    },
    /// 恢复包含机器本地标识的配置备份。
    RestoreMachineLocal {
        /// 客户端家族。
        client_id: String,
        /// 配置备份 ID。
        backup_id: String,
    },
}
