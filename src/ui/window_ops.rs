//! 主窗口最小化/恢复与退出辅助。

/// 退出整个应用。
pub(crate) fn quit_app() {
    nsh_core::element::desktop::quit();
}

#[cfg(windows)]
mod platform {
    use nsh_platform_windows::windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM},
            System::Threading::GetCurrentProcessId,
            UI::WindowsAndMessaging::{
                EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
                SetForegroundWindow, ShowWindow, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
            },
        },
    };

    /// 主窗口标题，与 `AppOptions.title` 保持一致。
    const WINDOW_TITLE: &str = "DDNet Launcher";

    /// 枚举当前进程主窗口时的中间状态。
    struct MainWindowSearch {
        pid: u32,
        found: Option<HWND>,
    }

    /// 枚举顶层窗口，匹配当前进程的可见主窗口标题。
    unsafe extern "system" fn enum_main_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam 由 find_main_window 传入，指向 EnumWindows 调用期间存活的栈上搜索状态。
        let search = &mut *(lparam.0 as *mut MainWindowSearch);
        // SAFETY: hwnd 由 EnumWindows 提供；只调用窗口查询 API，不取得所有权。
        let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        if !visible {
            return BOOL(1);
        }
        let mut title = [0u16; 256];
        // SAFETY: title 是可写的固定长度缓冲区；GetWindowTextW 只读取 hwnd 并写入该缓冲区。
        let copied = unsafe { GetWindowTextW(hwnd, &mut title) };
        if copied <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title[..copied as usize]);
        if title != WINDOW_TITLE {
            return BOOL(1);
        }
        let mut pid = 0u32;
        // SAFETY: pid 是有效的栈上可写引用；GetWindowThreadProcessId 只查询 hwnd 所属进程。
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != search.pid {
            return BOOL(1);
        }
        search.found = Some(hwnd);
        BOOL(0)
    }

    /// 查找当前进程的启动器主窗口，避免多实例时命中其他实例。
    fn find_main_window() -> Option<HWND> {
        let mut search = MainWindowSearch {
            // SAFETY: GetCurrentProcessId 无前置条件，仅返回当前进程 ID。
            pid: unsafe { GetCurrentProcessId() },
            found: None,
        };
        // SAFETY: lparam 指向本函数栈上存活的 search；回调只在枚举期间调用。
        let _ = unsafe {
            EnumWindows(
                Some(enum_main_window),
                LPARAM((&mut search as *mut MainWindowSearch) as isize),
            )
        };
        search.found
    }

    /// 最小化主窗口。
    pub(crate) fn minimize_main_window() {
        if let Some(hwnd) = find_main_window() {
            // SAFETY: hwnd 来自当前进程有效窗口句柄，ShowWindow 只修改该窗口显示状态。
            unsafe {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
        }
    }

    /// 从最小化恢复并前置主窗口。
    pub(crate) fn show_main_window() {
        if let Some(hwnd) = find_main_window() {
            // SAFETY: hwnd 来自当前进程有效窗口句柄，只操作该窗口状态并请求前置。
            unsafe {
                let command = if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                let _ = ShowWindow(hwnd, command);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    /// 非 Windows 平台暂无原生窗口最小化入口。
    pub(crate) fn minimize_main_window() {}
    /// 非 Windows 平台暂无原生窗口恢复入口。
    pub(crate) fn show_main_window() {}
}

/// 最小化主窗口。
pub(crate) use platform::minimize_main_window;
/// 从最小化恢复并前置主窗口。
pub(crate) use platform::show_main_window;
