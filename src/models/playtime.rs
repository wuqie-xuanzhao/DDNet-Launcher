//! 游玩时长计时与历史聚合模型。

use serde::{Deserialize, Serialize};

/// 一条持久化的游玩会话记录。
///
/// 时间戳均为 Unix 秒（UTC）；`ended_at` 为空表示会话仍在进行或等待恢复。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaySessionRecord {
    /// 会话自增 ID。
    pub id: i64,
    /// 对应客户端安装记录 ID，未知时为 `None`。
    pub client_installation_id: Option<String>,
    /// 启动时记录的客户端展示名称。
    pub client_name: String,
    /// 启动时记录的客户端类型标识。
    pub client_id: String,
    /// 启动时记录的客户端版本号。
    pub version: Option<String>,
    /// 客户端可执行文件路径，用于启动器重启后判断进程是否仍在运行。
    pub executable_path: String,
    /// 开始游玩的 Unix 时间戳（秒）。
    pub started_at: i64,
    /// 结束游玩的 Unix 时间戳（秒）；进行中为空。
    pub ended_at: Option<i64>,
    /// 最近一次确认进程仍在运行的时间戳（秒）。
    pub last_seen_at: i64,
}

/// 某一天内按客户端汇总的游玩时长。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaytimeClientTotal {
    /// 对应客户端安装记录 ID；旧记录或未知来源时为 `None`。
    #[serde(default)]
    pub client_installation_id: Option<String>,
    /// 客户端展示名称。
    pub client_name: String,
    /// 客户端类型标识。
    pub client_id: String,
    /// 客户端版本号。
    pub version: Option<String>,
    /// 该客户端在当天的累计游玩秒数。
    pub total_seconds: u64,
    /// 该客户端在当天的会话次数。
    pub session_count: u32,
    /// 该客户端最近一次会话的结束时间（Unix 秒）；进行中时为当前时间。
    pub last_played_at: Option<i64>,
}

/// 本地时区下某一天的游玩汇总。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaytimeDay {
    /// 本地日期，格式为 `YYYY-MM-DD`。
    pub date: String,
    /// 当天累计游玩秒数。
    pub total_seconds: u64,
    /// 当天涉及的会话次数。
    pub session_count: u32,
    /// 当天各客户端的游玩汇总，按时长从高到低排列。
    pub clients: Vec<PlaytimeClientTotal>,
}

/// 当前正在进行的游玩会话摘要。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ActivePlaySession {
    /// 对应客户端安装记录 ID；未知来源时为空。
    pub client_installation_id: Option<String>,
    /// 正在游玩的客户端类型标识。
    pub client_id: String,
    /// 正在游玩的客户端展示名称。
    pub client_name: String,
    /// 会话开始的 Unix 时间戳（秒）。
    pub started_at: i64,
    /// 截至快照生成时的已游玩秒数。
    pub elapsed_seconds: u64,
}

/// 首页游玩历史视图所需的完整聚合数据。
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlaytimeHistory {
    /// 生成快照时的本地日期，格式为 `YYYY-MM-DD`。
    pub today: String,
    /// 按本地日期升序排列的每日游玩汇总。
    pub days: Vec<PlaytimeDay>,
    /// 当前正在进行的游玩会话；没有时为空。
    pub active: Option<ActivePlaySession>,
}
