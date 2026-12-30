//! 用户配置方案（账号式配置档案）与 Steam 第三方覆盖模型。

use serde::{Deserialize, Serialize};

fn default_profile_schema_version() -> u32 {
    1
}

/// 配置方案文件分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigProfileFileCategory {
    /// 根级或客户端配置文件（`*.cfg`）。
    Cfg,
    /// 凭据文件（如 token / client id），属于敏感数据。
    Credential,
    /// 用户状态与统计文件。
    State,
    /// 配置包等用户内容文件。
    Content,
    /// 与机器绑定的本地标识，默认不应跨机恢复。
    MachineLocal,
}

/// 配置方案 v2 文件清单条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigProfileFile {
    /// 相对客户端配置根的 POSIX 路径。
    pub path: String,
    /// 文件字节数。
    pub size: u64,
    /// 文件内容小写十六进制 SHA-256 摘要。
    pub sha256: String,
    /// 文件分类。
    pub category: ConfigProfileFileCategory,
}

/// 配置方案（账号式配置档案）摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigProfile {
    /// 方案存储格式版本：1 为旧平铺配置，2 为相对路径 + 摘要清单。
    #[serde(default = "default_profile_schema_version")]
    pub schema_version: u32,
    /// 方案稳定 ID。
    pub id: String,
    /// 所属客户端类型（支持 ddnet / teeworlds / qmclient）。
    pub client_id: String,
    /// 玩家自定义方案名。
    pub display_name: String,
    /// 从配置文件解析出的玩家身份摘要（name / clan）。
    #[serde(default)]
    pub identity_summary: Option<String>,
    /// 方案包含的配置文件相对路径（仅配置文件，不含 maps / demos）。
    #[serde(default)]
    pub files: Vec<String>,
    /// 方案文件摘要清单（v2）；旧 v1 方案为空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_entries: Vec<ConfigProfileFile>,
    /// 创建时间（UTC RFC3339）。
    pub created_at: String,
    /// 最近更新时间（UTC RFC3339）。
    pub updated_at: String,
    /// 当前是否为该客户端的生效方案；仅运行时由服务层填充。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_active: bool,
}

/// 自动配置备份条目摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigBackupEntry {
    /// 备份稳定 ID。
    pub id: String,
    /// 所属客户端类型。
    pub client_id: String,
    /// 关联方案 ID；全局当前配置备份时为空。
    #[serde(default)]
    pub profile_id: Option<String>,
    /// 备份原因（例如切换方案前自动备份）。
    pub reason: String,
    /// 创建时间（UTC RFC3339）。
    pub created_at: String,
    /// 备份包含的文件名。
    #[serde(default)]
    pub files: Vec<String>,
}

/// Steam 第三方覆盖状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteamOverrideState {
    /// 未发现覆盖记录，目录保持 Steam / 手动状态。
    Official,
    /// 第三方覆盖仍然有效。
    Overridden,
    /// 覆盖记录存在，但 Steam 更新/文件变化导致覆盖失效。
    Invalidated,
}

/// Steam 第三方覆盖记录摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamOverrideRecord {
    /// Steam 游戏安装目录。
    pub install_dir: String,
    /// 覆盖的第三方客户端类型（qmclient / taterclient）。
    pub client_id: String,
    /// 覆盖的客户端版本。
    pub version: Option<String>,
    /// 是否在 Steam 更新后自动重新覆盖；默认关闭。
    #[serde(default)]
    pub auto_reapply: bool,
    /// 覆盖时记录的可执行文件相对路径。
    pub executable_relative_path: String,
    /// 覆盖时记录的可执行文件 SHA-256。
    pub installed_exe_sha256: String,
    /// 覆盖时 Steam appmanifest buildid；无法读取时为空。
    #[serde(default)]
    pub steam_build_id: Option<String>,
    /// 覆盖时间（UTC RFC3339）。
    pub applied_at: String,
    /// 覆盖时 official 目录相对安装目录的文件列表。
    #[serde(default)]
    pub official_files: Vec<String>,
    /// 覆盖包新增的相对文件列表。
    #[serde(default)]
    pub added_files: Vec<String>,
    /// 当前检测状态。
    #[serde(default)]
    pub state: Option<SteamOverrideState>,
}

/// Steam 覆盖检查结果。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamOverrideInspection {
    /// 目录是否位于 Steam `steamapps/common/ddnet` 路径。
    pub is_steam_install: bool,
    /// 当前覆盖状态。
    pub state: SteamOverrideState,
    /// 覆盖记录，未覆盖时为空。
    #[serde(default)]
    pub record: Option<SteamOverrideRecord>,
    /// 面向用户的说明。
    pub message: String,
}
