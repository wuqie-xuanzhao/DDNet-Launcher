//! 持久日志与诊断日志读取。
//!
//! 启动器在数据根目录 `logs/launcher.log` 记录运行日志，单文件超过阈值时轮转
//! 到 `launcher.log.1`。日志内容不包含配置方案或凭据文件正文。

use crate::paths;
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// 日志目录名（位于数据根目录下）。
pub const LOG_DIR_NAME: &str = "logs";
/// 当前日志文件名。
pub const LOG_FILE_NAME: &str = "launcher.log";
/// 单个日志文件的最大字节数，超过后轮转。
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// 日志轮转备份文件名。
const ROTATED_LOG_FILE_NAME: &str = "launcher.log.1";

#[derive(Clone, Debug)]
struct LogFilter {
    global: LevelFilter,
    targets: Vec<(String, LevelFilter)>,
}

impl LogFilter {
    fn from_env() -> Self {
        let Ok(raw) = std::env::var("RUST_LOG") else {
            return Self {
                global: LevelFilter::Info,
                targets: Vec::new(),
            };
        };
        let mut filter = Self {
            global: LevelFilter::Info,
            targets: Vec::new(),
        };
        let mut saw_global = false;
        for directive in raw
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            if let Some((target, level)) = directive.split_once('=') {
                if let Some(level) = parse_level(level) {
                    filter.targets.push((target.trim().to_string(), level));
                }
            } else if let Some(level) = parse_level(directive) {
                filter.global = level;
                saw_global = true;
            }
        }
        if !saw_global && filter.targets.is_empty() {
            filter.global = LevelFilter::Info;
        }
        filter
    }

    fn enabled_target(&self, target: &str, level: Level) -> bool {
        let best = self
            .targets
            .iter()
            .filter(|(prefix, _)| target.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, level)| *level)
            .unwrap_or(self.global);
        level <= best
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.enabled_target(metadata.target(), metadata.level())
    }

    fn max_level(&self) -> LevelFilter {
        self.targets
            .iter()
            .map(|(_, level)| *level)
            .fold(self.global, |left, right| left.max(right))
    }
}

fn parse_level(raw: &str) -> Option<LevelFilter> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(LevelFilter::Off),
        "error" => Some(LevelFilter::Error),
        "warn" | "warning" => Some(LevelFilter::Warn),
        "info" => Some(LevelFilter::Info),
        "debug" => Some(LevelFilter::Debug),
        "trace" => Some(LevelFilter::Trace),
        _ => None,
    }
}

struct LauncherLogger {
    filter: LogFilter,
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl Log for LauncherLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.filter.enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_log_line(record);
        if let Ok(mut guard) = self.file.lock() {
            let should_rotate = guard
                .as_ref()
                .and_then(|file| file.metadata().ok())
                .is_some_and(|metadata| metadata.len() >= MAX_LOG_BYTES);
            if should_rotate {
                *guard = None;
                rotate_log_file(&self.path);
                *guard = open_log_file(&self.path);
            }
            if let Some(file) = guard.as_mut() {
                let _ = file.write_all(line.as_bytes());
            }
        }
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(line.as_bytes());
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(file) = guard.as_mut() {
                let _ = file.flush();
            }
        }
    }
}

fn format_log_line(record: &Record<'_>) -> String {
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| format!("{}", OffsetDateTime::now_utc().unix_timestamp()));
    format!(
        "[{timestamp}] [{}] [{}] {}\n",
        record.level(),
        record.target(),
        record.args()
    )
}

/// 返回当前持久日志文件路径。
pub fn log_file_path() -> PathBuf {
    paths::data_root().join(LOG_DIR_NAME).join(LOG_FILE_NAME)
}

/// 初始化持久日志；重复调用时后续调用直接返回。
pub fn init() {
    let path = log_file_path();
    let filter = LogFilter::from_env();
    let max_level = filter.max_level();
    let file = open_log_file(&path);
    let logger = LauncherLogger {
        filter,
        path,
        file: Mutex::new(file),
    };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(max_level);
    }
}

fn open_log_file(path: &Path) -> Option<File> {
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return None;
        }
    }
    if let Ok(metadata) = fs::metadata(path) {
        if metadata.len() >= MAX_LOG_BYTES {
            rotate_log_file(path);
        }
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

fn rotate_log_file(path: &Path) {
    let rotated = path.with_file_name(ROTATED_LOG_FILE_NAME);
    if rotated.exists() {
        let _ = fs::remove_file(&rotated);
    }
    let _ = fs::rename(path, &rotated);
}

/// 读取当前日志文件末尾最多 `max_lines` 行。
pub fn read_recent_lines(max_lines: usize) -> Vec<String> {
    read_recent_lines_from(&log_file_path(), max_lines)
}

/// 读取指定文本文件末尾最多 `max_lines` 行；不存在或读取失败时返回空。
pub fn read_recent_lines_from(path: &Path, max_lines: usize) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    tail_lines(&text, max_lines)
}

fn tail_lines(text: &str, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].to_vec()
}

/// 日志级别对应的显示名称。
pub fn level_label(level: Level) -> &'static str {
    match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN",
        Level::Info => "INFO",
        Level::Debug => "DEBUG",
        Level::Trace => "TRACE",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_lines_returns_only_requested_tail() {
        let text = "one\ntwo\nthree\n";
        assert_eq!(
            tail_lines(text, 2),
            vec!["two".to_string(), "three".to_string()]
        );
        assert!(tail_lines(text, 0).is_empty());
        assert_eq!(tail_lines(text, 10).len(), 3);
    }

    #[test]
    fn read_recent_lines_from_missing_file_is_empty() {
        let dir = tempfile::tempdir().expect("临时目录");
        assert!(read_recent_lines_from(&dir.path().join("missing.log"), 10).is_empty());
    }

    #[test]
    fn level_label_matches_log_levels() {
        assert_eq!(level_label(Level::Error), "ERROR");
        assert_eq!(level_label(Level::Warn), "WARN");
        assert_eq!(level_label(Level::Info), "INFO");
    }

    #[test]
    fn log_filter_parses_target_directives() {
        let filter = LogFilter {
            global: LevelFilter::Warn,
            targets: vec![
                ("ddnet_launcher".to_string(), LevelFilter::Debug),
                ("ddnet_launcher::ui".to_string(), LevelFilter::Error),
            ],
        };
        assert!(filter.enabled_target("ddnet_launcher::service", Level::Debug));
        assert!(filter.enabled_target("ddnet_launcher::ui", Level::Error));
        assert!(!filter.enabled_target("ddnet_launcher::ui", Level::Warn));
        assert!(!filter.enabled_target("other", Level::Info));
        assert!(filter.enabled_target("other", Level::Warn));
    }

    #[test]
    fn open_log_file_rotates_when_size_limit_reached() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("logs/launcher.log");
        fs::create_dir_all(path.parent().expect("日志父目录")).expect("创建日志目录");
        let file = File::create(&path).expect("创建大日志");
        file.set_len(MAX_LOG_BYTES).expect("设置日志大小");
        drop(file);
        let opened = open_log_file(&path).expect("打开轮转后的日志");
        drop(opened);
        assert!(dir.path().join("logs/launcher.log.1").is_file());
        assert!(path.is_file());
    }
}
