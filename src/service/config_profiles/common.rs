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

/// 按客户端白名单收集当前共享配置根下的文件（相对路径, 字节）。
///
/// DDNet / Teeworlds 仅收集根级 `*.cfg`；QmClient 只收集固定白名单文件与
/// `qmclient/config/packages/**/*.qmconfig`，不触碰 cache / runtime / rank1 等目录。
pub(crate) fn collect_profile_files(
    client_id: &str,
    config_dir: &Path,
) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    match client_id {
        "ddnet" | "teeworlds" => read_cfg_files(config_dir),
        "qmclient" => collect_qmclient_files(config_dir),
        _ => Err(ManagerError::Internal(format!(
            "不支持的配置方案客户端：{client_id}"
        ))),
    }
}

fn collect_qmclient_files(config_dir: &Path) -> Result<Vec<(String, Vec<u8>)>, ManagerError> {
    let mut paths: Vec<String> = Vec::new();
    for path in QM_CFG_PATHS
        .iter()
        .chain(QM_CREDENTIAL_PATHS)
        .chain(QM_MACHINE_LOCAL_PATHS)
        .chain(QM_STATE_PATHS)
    {
        if config_dir.join(path).is_file() {
            paths.push((*path).to_string());
        }
    }
    paths.extend(list_qm_package_files(config_dir)?);
    paths.sort();
    paths.dedup();
    if paths.len() > MAX_PROFILE_FILES {
        return Err(ManagerError::Internal(format!(
            "QmClient 配置文件数量超过上限（{MAX_PROFILE_FILES} 个）。"
        )));
    }
    let mut out = Vec::with_capacity(paths.len());
    let mut total = 0u64;
    for path in paths {
        if file_category("qmclient", &path).is_none() {
            continue;
        }
        let full = config_dir.join(&path);
        let meta = match fs::symlink_metadata(&full) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(ManagerError::Internal(format!(
                    "读取配置文件信息失败 {path}：{error}"
                )))
            }
        };
        // 仅接受普通文件，跳过符号链接等非普通条目。
        if !meta.file_type().is_file() {
            continue;
        }
        let limit = max_file_bytes("qmclient", &path);
        if meta.len() > limit {
            continue;
        }
        let bytes = fs::read(&full).map_err(|error| {
            ManagerError::Internal(format!("读取配置文件 {path} 失败：{error}"))
        })?;
        if bytes.len() as u64 > limit {
            continue;
        }
        total = total.saturating_add(bytes.len() as u64);
        if total > MAX_PROFILE_TOTAL_BYTES {
            return Err(ManagerError::Internal(
                "QmClient 配置文件总大小超过上限，拒绝收集。".to_string(),
            ));
        }
        out.push((path, bytes));
    }
    Ok(out)
}

/// 列出 `qmclient/config/packages/` 下递归的 `*.qmconfig` 相对路径。
fn list_qm_package_files(config_dir: &Path) -> Result<Vec<String>, ManagerError> {
    let packages_dir = config_dir.join("qmclient/config/packages");
    if !packages_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in WalkDir::new(&packages_dir)
        .follow_links(false)
        .max_depth(16)
    {
        let entry = entry
            .map_err(|error| ManagerError::Internal(format!("读取配置包目录失败：{error}")))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(config_dir)
            .map_err(|_| ManagerError::Internal("读取配置包相对路径失败。".to_string()))?;
        let Some(relative) = relative.to_str() else {
            continue;
        };
        let relative = relative.replace('\\', "/");
        if !relative.to_ascii_lowercase().ends_with(".qmconfig") {
            continue;
        }
        if file_category("qmclient", &relative).is_none() {
            continue;
        }
        paths.push(relative);
        if paths.len() > MAX_PROFILE_FILES {
            return Err(ManagerError::Internal(format!(
                "QmClient 配置包文件数量超过上限（{MAX_PROFILE_FILES} 个）。"
            )));
        }
    }
    paths.sort();
    Ok(paths)
}

/// 判断文件名是否为根级配置脚本。
pub(crate) fn is_cfg_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cfg"))
}

/// 校验配置方案内的相对 POSIX 路径。
///
/// 拒绝绝对路径、盘符、反斜杠、空段、`.`/`..`、控制字符与 Windows 保留设备名。
pub(crate) fn validate_relative_path(path: &str) -> Result<(), ManagerError> {
    if path.is_empty() || path.len() > 512 {
        return Err(ManagerError::Internal(format!("非法配置方案路径：{path}")));
    }
    if path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return Err(ManagerError::Internal(format!("非法配置方案路径：{path}")));
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > 16 {
        return Err(ManagerError::Internal(format!(
            "配置方案路径层级过深：{path}"
        )));
    }
    for segment in segments {
        if segment.is_empty() || segment == "." || segment == ".." || segment.len() > 200 {
            return Err(ManagerError::Internal(format!("非法配置方案路径：{path}")));
        }
        if segment.starts_with(' ') || segment.ends_with(' ') || segment.ends_with('.') {
            return Err(ManagerError::Internal(format!("非法配置方案路径：{path}")));
        }
        if segment
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return Err(ManagerError::Internal(format!("非法配置方案路径：{path}")));
        }
        if is_reserved_windows_name(segment) {
            return Err(ManagerError::Internal(format!(
                "配置方案路径包含保留名称：{path}"
            )));
        }
    }
    Ok(())
}

fn is_reserved_windows_name(segment: &str) -> bool {
    let upper = segment.to_ascii_uppercase();
    let base = upper.split('.').next().unwrap_or(&upper);
    if matches!(base, "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let rest = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"));
    matches!(
        rest,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
    )
}

/// 返回路径在指定客户端白名单内的分类；不在白名单内返回 `None`。
pub(crate) fn file_category(client_id: &str, path: &str) -> Option<ConfigProfileFileCategory> {
    if validate_relative_path(path).is_err() {
        return None;
    }
    match client_id {
        "ddnet" | "teeworlds" => {
            if !path.contains('/') && is_cfg_file(Path::new(path)) {
                Some(ConfigProfileFileCategory::Cfg)
            } else {
                None
            }
        }
        "qmclient" => {
            if QM_CFG_PATHS.contains(&path) {
                Some(ConfigProfileFileCategory::Cfg)
            } else if QM_CREDENTIAL_PATHS.contains(&path) {
                Some(ConfigProfileFileCategory::Credential)
            } else if QM_MACHINE_LOCAL_PATHS.contains(&path) {
                Some(ConfigProfileFileCategory::MachineLocal)
            } else if QM_STATE_PATHS.contains(&path) {
                Some(ConfigProfileFileCategory::State)
            } else if let Some(rest) = path.strip_prefix(QM_PACKAGES_PREFIX) {
                if !rest.is_empty() && rest.to_ascii_lowercase().ends_with(".qmconfig") {
                    Some(ConfigProfileFileCategory::Content)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 按选项过滤 `machine_local` 文件；默认不跨机覆盖本机机器标识。
pub(super) fn filter_machine_local(
    client_id: &str,
    mut files: Vec<(String, Vec<u8>)>,
    include_machine_local: bool,
) -> Vec<(String, Vec<u8>)> {
    if include_machine_local {
        return files;
    }
    files.retain(|(path, _)| {
        file_category(client_id, path) != Some(ConfigProfileFileCategory::MachineLocal)
    });
    files
}

/// 返回该配置文件允许的最大字节数。
pub(crate) fn max_file_bytes(client_id: &str, path: &str) -> u64 {
    if client_id == "qmclient" && path.to_ascii_lowercase().ends_with(".qmconfig") {
        MAX_QM_CONFIG_FILE_BYTES
    } else {
        MAX_CONFIG_FILE_BYTES
    }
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
