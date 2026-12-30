//! 配置文件的读取与玩家 ID 解析辅助。

use super::{
    MAX_CONFIG_FILE_BYTES, MAX_PROFILE_FILES, MAX_PROFILE_TOTAL_BYTES, MAX_QM_CONFIG_FILE_BYTES,
};
use crate::error::ManagerError;
use crate::models::ConfigProfileFileCategory;
use std::fs;
use std::path::Path;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use walkdir::WalkDir;

/// QmClient 明确纳入方案的 `cfg` 文件（相对客户端配置根）。
const QM_CFG_PATHS: &[&str] = &[
    "qmclient/settings.cfg",
    "qmclient/config/qmclient_profiles.cfg",
    "qmclient/config/qmclient_chatbinds.cfg",
    "qmclient/config/qmclient_warlist.cfg",
];
/// QmClient 凭据文件（相对客户端配置根）。
const QM_CREDENTIAL_PATHS: &[&str] = &[
    "qmclient/config/credentials/title_token.txt",
    "qmclient/config/credentials/developer_token.txt",
    "qmclient/config/credentials/playtime_client_id.txt",
];
/// QmClient 与机器绑定的本地标识文件。
const QM_MACHINE_LOCAL_PATHS: &[&str] = &["qmclient/config/credentials/voice_machine_id.txt"];
/// QmClient 精确状态文件（相对客户端配置根）。
const QM_STATE_PATHS: &[&str] = &[
    "qmclient/state/statistics.json",
    "qmclient/state/maps/categories.json",
    "qmclient/state/maps/history.json",
    "qmclient/state/maps/notes.json",
    "qmclient/state/maps/local_tags.txt",
    "ddnet-saves.txt",
    "input_overlay.json",
];
/// QmClient 配置包目录前缀；其下递归 `*.qmconfig` 纳入方案。
const QM_PACKAGES_PREFIX: &str = "qmclient/config/packages/";

/// 读取配置目录中可纳入方案的 `*.cfg` 文件。
pub(crate) fn read_cfg_files(config_dir: &Path) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(config_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(error) => {
            return Err(ManagerError::Internal(format!(
                "读取客户端配置目录失败：{error}"
            )))
        }
    };
    for entry in entries {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取客户端配置文件失败：{error}")))?;
        let path = entry.path();
        if !path.is_file() || !is_cfg_file(&path) {
            continue;
        }
        let size = entry
            .metadata()
            .map_err(|error| ManagerError::Internal(format!("读取配置文件信息失败：{error}")))?
            .len();
        if size > MAX_CONFIG_FILE_BYTES {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let bytes = fs::read(&path).map_err(|error| {
            ManagerError::Internal(format!("读取配置文件 {name} 失败：{error}"))
        })?;
        out.push((name.to_string(), bytes));
    }
    out.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(out)
}

/// 判断文件名是否为根级配置脚本。
pub(crate) fn is_cfg_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cfg"))
}

/// 从配置文件解析玩家玩家 ID / 战队摘要；与配置名称无关。
///
/// DDNet 实际使用 `player_name` / `player_clan`，Teeworlds 及旧配置可能使用
/// `name` / `clan`；同时优先读取主设置文件，避免被第三方客户端附属配置文件干扰。
pub(crate) fn parse_identity(files: &[(String, Vec<u8>)]) -> Option<String> {
    let mut ordered: Vec<&(String, Vec<u8>)> = files.iter().collect();
    ordered.sort_by_key(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        if lower == "settings_ddnet.cfg"
            || lower == "settings_tee.cfg"
            || lower == "qmclient/settings.cfg"
        {
            0
        } else {
            1
        }
    });
    let mut name = None;
    let mut clan = None;
    for (_, bytes) in ordered {
        let text = String::from_utf8_lossy(bytes);
        for line in text.lines() {
            let line = line.trim();
            if name.is_none() {
                name = parse_cfg_string_value(line, "player_name")
                    .or_else(|| parse_cfg_string_value(line, "name"));
            }
            if clan.is_none() {
                clan = parse_cfg_string_value(line, "player_clan")
                    .or_else(|| parse_cfg_string_value(line, "clan"));
            }
        }
    }
    match (name, clan) {
        (Some(name), Some(clan)) if !clan.is_empty() => Some(format!("{name} · {clan}")),
        (Some(name), _) => Some(name),
        (None, Some(clan)) if !clan.is_empty() => Some(clan),
        _ => None,
    }
}

fn parse_cfg_string_value(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?;
    if !rest.starts_with(char::is_whitespace) && !rest.starts_with('"') {
        return None;
    }
    let rest = rest.trim_start();
    let value = if let Some(value) = rest.strip_prefix('"') {
        value.split('"').next().unwrap_or_default()
    } else {
        rest.split_whitespace().next().unwrap_or_default()
    };
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// 生成 UTC RFC3339 时间文本。
pub(crate) fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}
