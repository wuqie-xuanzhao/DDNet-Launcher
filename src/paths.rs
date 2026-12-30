//! 数据与缓存目录解析。
//!
//! 目录策略与旧版启动器保持一致：可执行文件旁存在 `.portable` 标记时使用便携目录，
//! 否则使用系统数据目录，数据库仍位于数据根目录下，避免升级后丢失已有注册信息。

use std::path::{Path, PathBuf};

/// 便携模式标记文件名。
const PORTABLE_MARKER: &str = ".portable";

/// 客户端管理器数据文件名。
pub const DATABASE_FILE_NAME: &str = "ddnet-launcher.sqlite";
/// 旧品牌数据文件名，用于首次启动时迁移已有注册表。
pub const LEGACY_DATABASE_FILE_NAME: &str = "ddnet-manager.sqlite";

/// 首次引导与界面状态文件名。
pub const LAUNCHER_STATE_FILE_NAME: &str = "launcher-state.json";
/// 默认备份目录名（位于数据根目录下）。
pub const BACKUP_DIR_NAME: &str = "backups";

/// 返回可执行文件所在目录。
fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

/// 是否处于便携模式（可执行文件旁存在 `.portable`）。
pub fn is_portable() -> bool {
    executable_dir().is_some_and(|dir| dir.join(PORTABLE_MARKER).exists())
}

/// 返回应用数据根目录。
///
/// 便携模式使用 `<exe_dir>/data`；普通模式沿用 `dirs::data_dir()` 根目录，
/// 首次迁移旧版 `ddnet-manager.sqlite` 后使用 `ddnet-launcher.sqlite`。
pub fn data_root() -> PathBuf {
    if let Some(dir) = executable_dir().filter(|_| is_portable()) {
        return dir.join("data");
    }
    dirs::data_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 返回应用缓存根目录。
///
/// 便携模式缓存跟随数据目录；普通模式使用系统缓存目录下的 `ddnet-launcher`。
pub fn cache_root() -> PathBuf {
    if is_portable() {
        return data_root().join("cache");
    }
    dirs::cache_dir()
        .unwrap_or_else(data_root)
        .join("ddnet-launcher")
}

/// 返回 SQLite 注册表路径。
pub fn database_path() -> PathBuf {
    data_root().join(DATABASE_FILE_NAME)
}

/// 返回旧品牌 SQLite 注册表路径。
pub fn legacy_database_path() -> PathBuf {
    data_root().join(LEGACY_DATABASE_FILE_NAME)
}

/// 返回首次引导与界面状态文件路径。
pub fn launcher_state_path() -> PathBuf {
    data_root().join(LAUNCHER_STATE_FILE_NAME)
}

/// 返回默认备份目录路径。
pub fn default_backup_dir() -> PathBuf {
    data_root().join(BACKUP_DIR_NAME)
}

/// 把路径规约为统一使用正斜杠的展示与持久化文本。
pub fn normalize_path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 返回首次运行安装 QmClient Setup 时的默认目标目录。
pub fn default_qmclient_client_dir() -> PathBuf {
    if is_portable() {
        return data_root().join("clients").join("qmclient");
    }
    dirs::data_local_dir()
        .unwrap_or_else(data_root)
        .join("DDNetLauncher")
        .join("qmclient")
}

/// 返回首次运行下载 DDNet 时的默认目标目录。
pub fn default_ddnet_client_dir() -> PathBuf {
    if is_portable() {
        return data_root().join("clients").join("ddnet");
    }
    dirs::data_local_dir()
        .unwrap_or_else(data_root)
        .join("DDNetLauncher")
        .join("client")
}

/// 确保目录存在，返回原目录路径。
pub fn ensure_dir(path: &Path) -> Result<&Path, std::io::Error> {
    std::fs::create_dir_all(path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_and_database_share_data_root() {
        let root = data_root();
        assert_eq!(database_path(), root.join(DATABASE_FILE_NAME));
        assert_eq!(launcher_state_path(), root.join(LAUNCHER_STATE_FILE_NAME));
    }

    #[test]
    fn default_backup_dir_lives_under_data_root() {
        assert_eq!(default_backup_dir(), data_root().join(BACKUP_DIR_NAME));
    }

    #[test]
    fn default_client_dir_is_absolute() {
        assert!(default_ddnet_client_dir().is_absolute());
        assert!(default_qmclient_client_dir().is_absolute());
    }
}
