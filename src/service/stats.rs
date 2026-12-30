//! 游玩统计导出与诊断信息导出。
//!
//! 导出内容只包含会话元数据、客户端登记摘要、配置方案文件数量与最近日志尾部；
//! 绝不读取或写入配置方案/凭据文件的正文内容。

use super::playtime::{current_unix_timestamp, playtime_history_from_sessions};
use super::Backend;
use crate::error::ManagerError;
use crate::logging;
use crate::models::playtime::{PlaySessionRecord, PlaytimeHistory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 统计导出格式版本。
const STATS_EXPORT_SCHEMA_VERSION: u32 = 1;
/// 诊断导出格式版本。
const DIAGNOSTICS_SCHEMA_VERSION: u32 = 1;
/// 诊断日志尾部最多保留行数。
const DIAGNOSTIC_LOG_TAIL_LINES: usize = 300;
/// 更新 helper 日志尾部最多保留行数。
const DIAGNOSTIC_HELPER_LOG_TAIL_LINES: usize = 100;

/// 按客户端/版本聚合的游玩统计。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaytimeStatsClient {
    /// 客户端安装记录 ID。
    pub client_installation_id: Option<String>,
    /// 客户端类型标识。
    pub client_id: String,
    /// 客户端展示名称。
    pub client_name: String,
    /// 客户端版本号。
    pub version: Option<String>,
    /// 累计游玩秒数。
    pub total_seconds: u64,
    /// 会话次数。
    pub session_count: u32,
    /// 最近一次游玩的 Unix 时间戳（秒）。
    pub last_played_at: Option<i64>,
}

/// 游玩统计导出文件结构。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaytimeStatsExport {
    /// 导出格式版本。
    pub schema_version: u32,
    /// 导出时的 Unix 时间戳（秒）。
    pub generated_at: i64,
    /// 全部会话累计秒数。
    pub total_seconds: u64,
    /// 会话总数。
    pub total_sessions: usize,
    /// 按客户端/版本聚合的统计。
    pub clients: Vec<PlaytimeStatsClient>,
    /// 原始会话明细（含客户端名称与版本，不含配置内容）。
    pub sessions: Vec<PlaySessionRecord>,
    /// 当前首页使用的聚合历史视图。
    pub history: PlaytimeHistory,
}

/// 诊断导出中的路径摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsPaths {
    /// 数据根目录。
    pub data_root: String,
    /// 缓存根目录。
    pub cache_root: String,
    /// 数据库路径。
    pub database: String,
    /// 当前日志文件路径。
    pub log_file: String,
}

/// 诊断导出中的安全设置摘要（不包含代理 URL 等可能含凭据的配置）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsSettings {
    /// 启动后是否自动检查更新。
    pub auto_check_updates: bool,
    /// 是否开机自启。
    pub autostart: bool,
    /// 启动客户端后是否关闭面板。
    pub close_panel_after_launch: bool,
    /// 退出游戏后是否显示启动器。
    pub exit_game_show_launcher: bool,
    /// 关闭行为。
    pub close_behavior: String,
    /// 额外信任下载域名数量。
    pub extra_trusted_hosts_count: usize,
    /// 镜像前缀数量。
    pub mirror_prefixes_count: usize,
}

/// 诊断导出中的客户端登记摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsClient {
    /// 安装记录 ID。
    pub id: String,
    /// 客户端类型标识。
    pub client_id: String,
    /// 展示名称。
    pub display_name: String,
    /// 版本号。
    pub version: Option<String>,
    /// 健康状态。
    pub health: String,
    /// 是否受启动器管理。
    pub manager_owned: bool,
    /// 是否默认客户端。
    pub is_default: bool,
}

/// 诊断导出中的配置方案摘要（只含数量，不含文件名/内容）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsProfile {
    /// 方案 ID。
    pub id: String,
    /// 所属客户端类型。
    pub client_id: String,
    /// 方案名称。
    pub display_name: String,
    /// 文件总数。
    pub file_count: usize,
    /// 凭据文件数量。
    pub credential_count: usize,
    /// 机器本地文件数量。
    pub machine_local_count: usize,
}

/// 诊断导出中的启动器自更新状态摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsUpdate {
    /// 当前版本。
    pub current_version: String,
    /// 目标版本。
    pub latest_version: String,
    /// 当前阶段。
    pub phase: String,
    /// 是否安装形态为便携版。
    pub portable: bool,
    /// 最近错误。
    pub error: Option<String>,
}

/// 诊断导出文件结构。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsExport {
    /// 导出格式版本。
    pub schema_version: u32,
    /// 导出时间（UTC RFC3339）。
    pub generated_at: String,
    /// 启动器版本。
    pub app_version: String,
    /// 操作系统。
    pub os: String,
    /// 体系结构。
    pub arch: String,
    /// 是否便携模式。
    pub portable: bool,
    /// 路径摘要。
    pub paths: DiagnosticsPaths,
    /// 安全设置摘要。
    pub settings: DiagnosticsSettings,
    /// 客户端登记摘要。
    pub clients: Vec<DiagnosticsClient>,
    /// 配置方案摘要。
    pub config_profiles: Vec<DiagnosticsProfile>,
    /// 启动器更新状态摘要。
    pub app_update: Option<DiagnosticsUpdate>,
    /// 当前打开游玩会话数量。
    pub open_play_sessions: usize,
    /// 活跃下载任务恢复数量。
    pub download_recoveries: usize,
    /// 最近运行日志尾部（已脱敏）。
    pub log_tail: Vec<String>,
    /// 更新 helper 日志尾部（已脱敏）。
    pub helper_log_tail: Vec<String>,
}

impl Backend {
    /// 导出游玩统计 JSON 到指定路径；`None` 时写入数据目录 `exports/`。
    ///
    /// 返回实际写入的路径。
    pub fn export_playtime_stats(&self, output_path: Option<&str>) -> Result<String, ManagerError> {
        self.ensure_storage_idle()?;
        let sessions = self.registry.list_play_sessions()?;
        let now_epoch = current_unix_timestamp();
        let history = playtime_history_from_sessions(&sessions, now_epoch);
        let export = build_playtime_stats_export(sessions, history, now_epoch);
        let bytes = serde_json::to_vec_pretty(&export)
            .map_err(|error| ManagerError::Internal(format!("序列化游玩统计失败：{error}")))?;
        let path = resolve_export_path(output_path, &self.data_root, "playtime-stats")?;
        write_export_file(&path, &bytes)?;
        Ok(crate::paths::normalize_path_text(&path))
    }

    /// 导出诊断 JSON（含客户端/配置方案摘要与脱敏日志尾部）到指定路径。
    ///
    /// 不会读取配置方案或凭据文件正文；`None` 时写入数据目录 `exports/`。
    pub fn export_diagnostics(&self, output_path: Option<&str>) -> Result<String, ManagerError> {
        let report = build_diagnostics_report(self);
        let bytes = serde_json::to_vec_pretty(&report)
            .map_err(|error| ManagerError::Internal(format!("序列化诊断信息失败：{error}")))?;
        let path = resolve_export_path(output_path, &self.data_root, "diagnostics")?;
        write_export_file(&path, &bytes)?;
        Ok(crate::paths::normalize_path_text(&path))
    }
}

fn build_diagnostics_report(backend: &Backend) -> DiagnosticsExport {
    let settings = backend.load_settings().unwrap_or_default();
    let log_path = backend
        .data_root
        .join(logging::LOG_DIR_NAME)
        .join(logging::LOG_FILE_NAME);
    DiagnosticsExport {
        schema_version: DIAGNOSTICS_SCHEMA_VERSION,
        generated_at: utc_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        portable: crate::paths::is_portable(),
        paths: DiagnosticsPaths {
            data_root: crate::paths::normalize_path_text(&backend.data_root),
            cache_root: crate::paths::normalize_path_text(&backend.cache_dir),
            database: crate::paths::normalize_path_text(
                &backend.data_root.join(crate::paths::DATABASE_FILE_NAME),
            ),
            log_file: crate::paths::normalize_path_text(&log_path),
        },
        settings: DiagnosticsSettings {
            auto_check_updates: settings.auto_check_updates,
            autostart: settings.autostart,
            close_panel_after_launch: settings.close_panel_after_launch,
            exit_game_show_launcher: settings.exit_game_show_launcher,
            close_behavior: settings.close_behavior,
            extra_trusted_hosts_count: settings.extra_trusted_hosts.len(),
            mirror_prefixes_count: settings.mirror_prefixes.len(),
        },
        clients: diagnostics_clients(backend),
        config_profiles: diagnostics_profiles(backend),
        app_update: diagnostics_update(backend),
        open_play_sessions: backend
            .registry
            .list_open_play_sessions()
            .map(|sessions| sessions.len())
            .unwrap_or(0),
        download_recoveries: backend
            .list_download_job_recoveries(None)
            .map(|jobs| jobs.len())
            .unwrap_or(0),
        log_tail: diagnostics_log_tail(&log_path, DIAGNOSTIC_LOG_TAIL_LINES),
        helper_log_tail: diagnostics_log_tail(
            &backend
                .data_root
                .join(crate::app_update::HELPER_LOG_FILE_NAME),
            DIAGNOSTIC_HELPER_LOG_TAIL_LINES,
        ),
    }
}

fn diagnostics_clients(backend: &Backend) -> Vec<DiagnosticsClient> {
    backend
        .list_clients()
        .unwrap_or_default()
        .into_iter()
        .map(|client| DiagnosticsClient {
            id: client.id,
            client_id: client.client_id,
            display_name: client.display_name,
            version: client.version,
            health: format!("{:?}", client.health),
            manager_owned: client.manager_owned,
            is_default: client.is_default,
        })
        .collect()
}

fn diagnostics_profiles(backend: &Backend) -> Vec<DiagnosticsProfile> {
    backend
        .list_config_profiles()
        .unwrap_or_default()
        .into_iter()
        .map(|profile| {
            let category_count = |category: crate::models::ConfigProfileFileCategory| {
                profile
                    .file_entries
                    .iter()
                    .filter(|entry| entry.category == category)
                    .count()
            };
            DiagnosticsProfile {
                id: profile.id,
                client_id: profile.client_id,
                display_name: profile.display_name,
                file_count: profile.file_entries.len().max(profile.files.len()),
                credential_count: category_count(
                    crate::models::ConfigProfileFileCategory::Credential,
                ),
                machine_local_count: category_count(
                    crate::models::ConfigProfileFileCategory::MachineLocal,
                ),
            }
        })
        .collect()
}

fn diagnostics_update(backend: &Backend) -> Option<DiagnosticsUpdate> {
    backend
        .load_app_update_state()
        .ok()
        .map(|update| DiagnosticsUpdate {
            current_version: update.current_version,
            latest_version: update.latest_version,
            phase: format!("{:?}", update.phase),
            portable: update.install_mode == crate::app_update::LaunchInstallMode::Portable,
            error: update.error,
        })
}

fn diagnostics_log_tail(path: &Path, max_lines: usize) -> Vec<String> {
    logging::read_recent_lines_from(path, max_lines)
        .into_iter()
        .map(|line| sanitize_log_line(&line))
        .collect()
}

fn build_playtime_stats_export(
    sessions: Vec<PlaySessionRecord>,
    history: PlaytimeHistory,
    now_epoch: i64,
) -> PlaytimeStatsExport {
    let mut clients: BTreeMap<String, PlaytimeStatsClient> = BTreeMap::new();
    let mut total_seconds = 0_u64;
    for session in &sessions {
        let end = session
            .ended_at
            .unwrap_or(now_epoch)
            .max(session.started_at);
        let seconds = end.saturating_sub(session.started_at).max(0) as u64;
        total_seconds = total_seconds.saturating_add(seconds);
        let key = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}",
            session.client_installation_id.as_deref().unwrap_or(""),
            session.client_id,
            session.version.as_deref().unwrap_or(""),
            session.client_name
        );
        let entry = clients.entry(key).or_insert_with(|| PlaytimeStatsClient {
            client_installation_id: session.client_installation_id.clone(),
            client_id: session.client_id.clone(),
            client_name: session.client_name.clone(),
            version: session.version.clone(),
            total_seconds: 0,
            session_count: 0,
            last_played_at: None,
        });
        entry.total_seconds = entry.total_seconds.saturating_add(seconds);
        entry.session_count = entry.session_count.saturating_add(1);
        entry.last_played_at = Some(entry.last_played_at.unwrap_or(end).max(end));
    }
    let mut clients: Vec<PlaytimeStatsClient> = clients.into_values().collect();
    clients.sort_by(|left, right| {
        right
            .total_seconds
            .cmp(&left.total_seconds)
            .then_with(|| left.client_name.cmp(&right.client_name))
            .then_with(|| left.client_id.cmp(&right.client_id))
    });
    PlaytimeStatsExport {
        schema_version: STATS_EXPORT_SCHEMA_VERSION,
        generated_at: now_epoch,
        total_seconds,
        total_sessions: sessions.len(),
        clients,
        sessions,
        history,
    }
}

fn sanitize_log_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("title_token")
        || lower.contains("developer_token")
        || lower.contains("password")
        || lower.contains("authorization")
        || lower.contains("bearer ")
    {
        return "[日志行包含敏感关键字，已脱敏]".to_string();
    }
    line.to_string()
}

fn utc_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| OffsetDateTime::now_utc().unix_timestamp().to_string())
}

fn resolve_export_path(
    output_path: Option<&str>,
    data_root: &Path,
    prefix: &str,
) -> Result<PathBuf, ManagerError> {
    if let Some(path) = output_path.map(str::trim).filter(|path| !path.is_empty()) {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Err(ManagerError::Internal(format!(
                "导出路径是一个目录：{}",
                path.display()
            )));
        }
        return Ok(path);
    }
    let stamp = OffsetDateTime::now_utc().unix_timestamp_nanos();
    Ok(data_root
        .join("exports")
        .join(format!("{prefix}-{stamp}.json")))
}

fn write_export_file(path: &Path, bytes: &[u8]) -> Result<(), ManagerError> {
    if path.is_dir() {
        return Err(ManagerError::Internal(format!(
            "导出路径是一个目录：{}",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|error| ManagerError::Internal(format!("创建导出目录失败：{error}")))?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("export.json");
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.tmp-{}-{}",
        std::process::id(),
        OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    fs::write(&tmp_path, bytes)
        .map_err(|error| ManagerError::Internal(format!("写入导出文件失败：{error}")))?;
    if let Err(error) = commit_export_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn commit_export_file(tmp_path: &Path, target: &Path) -> Result<(), ManagerError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
    let from = wide(tmp_path);
    let to = wide(target);
    // SAFETY: `from` 与 `to` 均为 NUL 结尾的 UTF-16 缓冲区且在调用期间存活；
    // MoveFileExW 原子替换目标文件，失败时保留原目标文件。
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| ManagerError::Internal(format!("提交导出文件失败：{error}")))
}

#[cfg(not(windows))]
fn commit_export_file(tmp_path: &Path, target: &Path) -> Result<(), ManagerError> {
    fs::rename(tmp_path, target)
        .map_err(|error| ManagerError::Internal(format!("提交导出文件失败：{error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_export_file_replaces_existing_file_without_leftovers() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("export.json");
        fs::write(&path, b"old").expect("写入旧文件");
        write_export_file(&path, b"new-content").expect("替换导出文件");
        assert_eq!(fs::read(&path).expect("读取新文件"), b"new-content");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("读取目录")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "export.json")
            .collect();
        assert!(leftovers.is_empty(), "不应残留临时或备份文件");
    }

    #[test]
    fn sanitize_log_line_redacts_sensitive_keywords() {
        assert_eq!(
            sanitize_log_line("title_token=secret"),
            "[日志行包含敏感关键字，已脱敏]"
        );
        assert_eq!(sanitize_log_line("normal line"), "normal line");
    }
}
