//! 系统集成能力：磁盘探测、快捷方式与开机自启。

use crate::error::ManagerError;
use std::path::{Path, PathBuf};

/// 磁盘探测结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct DiskProbe {
    /// 剩余可用字节数。
    pub free_bytes: u64,
    /// 磁盘总字节数。
    pub total_bytes: u64,
    /// 是否 SSD；`None` 表示无法判断。
    pub is_ssd: Option<bool>,
    /// 匹配到的挂载点。
    pub mount_point: String,
}

/// 快捷方式创建请求。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CreateShortcutsRequest {
    /// 目标可执行文件路径。
    pub executable_path: String,
    /// 工作目录。
    pub working_dir: String,
    /// 快捷方式显示名。
    pub display_name: String,
    /// 是否创建桌面快捷方式。
    pub desktop: bool,
    /// 是否创建开始菜单快捷方式。
    pub start_menu: bool,
}

/// 探测给定路径所在磁盘的空间与介质类型。
pub fn probe_disk(path: String) -> Result<DiskProbe, ManagerError> {
    use sysinfo::Disks;
    let raw_target = Path::new(&path);
    let canonical = raw_target
        .canonicalize()
        .unwrap_or_else(|_| raw_target.to_path_buf());
    let disks = Disks::new_with_refreshed_list()
        .map_err(|error| ManagerError::Internal(format!("failed to read disks: {error}")))?;
    let best = disks
        .iter()
        .filter(|disk| canonical.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count());
    let Some(disk) = best else {
        return Err(ManagerError::NotFound(format!(
            "no disk matches path: {path}"
        )));
    };
    let is_ssd = match disk.kind() {
        sysinfo::DiskKind::HDD => Some(false),
        sysinfo::DiskKind::SSD => Some(true),
        sysinfo::DiskKind::Unknown(_) => None,
    };
    Ok(DiskProbe {
        free_bytes: disk.available_space(),
        total_bytes: disk.total_space(),
        is_ssd,
        mount_point: disk.mount_point().to_string_lossy().to_string(),
    })
}

/// 创建桌面与开始菜单快捷方式。
pub fn create_shortcuts(request: CreateShortcutsRequest) -> Result<(), ManagerError> {
    let display_name = request.display_name.trim();
    if display_name.is_empty() {
        return Err(ManagerError::Internal(
            "display_name must not be empty".to_string(),
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let mut targets: Vec<PathBuf> = Vec::new();
        if request.desktop {
            targets.push(windows_known_dir(dirs::desktop_dir)?);
        }
        if request.start_menu {
            let appdata = dirs::config_dir().ok_or_else(|| {
                ManagerError::Internal("cannot resolve Windows config dir".to_string())
            })?;
            targets.push(
                appdata
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }
        if targets.is_empty() {
            return Ok(());
        }
        create_windows_shortcuts_batch(
            &request.executable_path,
            &request.working_dir,
            display_name,
            &targets,
        )
    }

    #[cfg(target_os = "linux")]
    {
        let home = dirs::home_dir()
            .ok_or_else(|| ManagerError::Internal("cannot resolve home dir".to_string()))?;
        if request.desktop {
            create_linux_desktop_file(
                &request.executable_path,
                &request.working_dir,
                display_name,
                home.join("Desktop"),
            )?;
        }
        if request.start_menu {
            create_linux_desktop_file(
                &request.executable_path,
                &request.working_dir,
                display_name,
                home.join(".local").join("share").join("applications"),
            )?;
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let _ = request;
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = request;
        Err(ManagerError::Internal(
            "create_shortcuts: unsupported platform".to_string(),
        ))
    }
}

#[cfg(target_os = "windows")]
fn windows_known_dir(resolver: fn() -> Option<PathBuf>) -> Result<PathBuf, ManagerError> {
    resolver()
        .ok_or_else(|| ManagerError::Internal("cannot resolve Windows known directory".to_string()))
}

#[cfg(target_os = "windows")]
fn create_windows_shortcuts_batch(
    exe: &str,
    workdir: &str,
    name: &str,
    target_dirs: &[PathBuf],
) -> Result<(), ManagerError> {
    let mut script = String::from("$ws = New-Object -ComObject WScript.Shell; ");
    for dir in target_dirs {
        std::fs::create_dir_all(dir).map_err(|error| {
            ManagerError::Internal(format!("create target dir failed: {error}"))
        })?;
        let lnk_path = dir.join(format!("{name}.lnk"));
        script.push_str(&format!(
            "$s = $ws.CreateShortcut(\"{}\"); $s.TargetPath = \"{}\"; $s.WorkingDirectory = \"{}\"; $s.Save(); ",
            lnk_path.to_string_lossy().replace('"', "`\""),
            exe.replace('"', "`\""),
            workdir.replace('"', "`\"")
        ));
    }
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|error| ManagerError::Internal(format!("powershell launch failed: {error}")))?;
    if !output.status.success() {
        return Err(ManagerError::Internal(format!(
            "powershell exit {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn create_linux_desktop_file(
    exe: &str,
    workdir: &str,
    name: &str,
    target_dir: PathBuf,
) -> Result<(), ManagerError> {
    std::fs::create_dir_all(&target_dir)
        .map_err(|error| ManagerError::Internal(format!("create target dir failed: {error}")))?;
    let file_name = name
        .to_ascii_lowercase()
        .replace(|c: char| !c.is_alphanumeric(), "-");
    let path = target_dir.join(format!("{file_name}.desktop"));
    let content = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec={exe}\nPath={workdir}\nTerminal=false\nCategories=Game;\n"
    );
    std::fs::write(&path, content)
        .map_err(|error| ManagerError::Internal(format!("write .desktop failed: {error}")))?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    Ok(())
}

/// 判断 `reg delete` 输出是否表示值本来就不存在。
pub(crate) fn reg_delete_indicates_value_missing(output: &str) -> bool {
    output.contains("unable to find") || output.contains("找不到")
}

/// 同步开机自启注册表项（仅 Windows）。
#[cfg(target_os = "windows")]
pub(crate) fn set_autostart_registry(enabled: bool) -> Result<(), ManagerError> {
    let exe_path = std::env::current_exe().map_err(|error| {
        ManagerError::Internal(format!("Failed to get current exe path: {error}"))
    })?;
    let exe_str = exe_path.to_string_lossy().to_string();
    let output = if enabled {
        std::process::Command::new("reg")
            .args([
                "add",
                "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                "/v",
                "DDNetManager",
                "/t",
                "REG_SZ",
                "/d",
                &exe_str,
                "/f",
            ])
            .output()
    } else {
        std::process::Command::new("reg")
            .args([
                "delete",
                "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                "/v",
                "DDNetManager",
                "/f",
            ])
            .output()
    };
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) if !enabled => {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stderr),
                String::from_utf8_lossy(&output.stdout)
            );
            if reg_delete_indicates_value_missing(&combined) {
                Ok(())
            } else {
                Err(ManagerError::Internal(format!(
                    "reg delete failed (exit {:?}): {combined}",
                    output.status.code()
                )))
            }
        }
        Ok(output) => Err(ManagerError::Internal(format!(
            "reg add failed (exit {:?}): {}{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        ))),
        Err(error) => Err(ManagerError::Internal(format!(
            "Failed to run reg command: {error}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reg_delete_missing_messages_are_recognized() {
        assert!(reg_delete_indicates_value_missing(
            "ERROR: The system was unable to find the specified registry key or value."
        ));
        assert!(reg_delete_indicates_value_missing(
            "错误: 系统找不到指定的注册表项或值。"
        ));
        assert!(!reg_delete_indicates_value_missing("Access is denied."));
    }

    #[test]
    fn shortcuts_reject_empty_name() {
        let request = CreateShortcutsRequest {
            executable_path: "DDNet.exe".to_string(),
            working_dir: ".".to_string(),
            display_name: "   ".to_string(),
            desktop: true,
            start_menu: false,
        };
        assert!(create_shortcuts(request).is_err());
    }
}
