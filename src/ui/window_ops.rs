//! 主窗口最小化/恢复与退出辅助。

/// 从窗口过程线程投递到引擎线程的窗口动画命令。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowCommand {
    /// 播放中心收缩动画后最小化。
    MinimizeAnimated,
    /// 从中心展开已收起的窗口。
    RevealFromCenter,
    /// 系统直接最小化（未走应用动画）时标记收起进度。
    MarkMinimized,
    /// 中心收起后切换全屏，再从中心展开。
    ToggleFullscreen,
}

/// 窗口过程线程与引擎线程之间待处理的动画命令队列。
static WINDOW_COMMANDS: std::sync::Mutex<Vec<WindowCommand>> = std::sync::Mutex::new(Vec::new());

/// 窗口过程线程投递动画命令；引擎线程定时取出执行。
fn enqueue_window_command(command: WindowCommand) {
    if let Ok(mut queue) = WINDOW_COMMANDS.lock() {
        queue.push(command);
    }
}

/// 引擎线程取出并清空待处理的窗口动画命令。
pub(crate) fn drain_window_commands() -> Vec<WindowCommand> {
    match WINDOW_COMMANDS.lock() {
        Ok(mut queue) => std::mem::take(&mut *queue),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// 退出整个应用。
pub(crate) fn quit_app() {
    nsh_core::element::desktop::quit();
}

#[cfg(windows)]
mod platform {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

    use nsh_platform_windows::windows::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
            System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId},
            UI::WindowsAndMessaging::{
                BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowTextW,
                GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
                ShowWindow, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
            },
        },
    };

    /// 主窗口标题，与 `AppOptions.title` 保持一致。
    const WINDOW_TITLE: &str = "DDNet Launcher";
    /// 主窗口子类化后的自绘最小化请求消息（避开 nsh 已占用的 WM_APP + 1..+8）。
    const WM_ANIMATE_MINIMIZE: u32 = 0x8000 + 0x20;
    /// 主窗口恢复后请求播放中心展开动画。
    const WM_ANIMATE_RESTORE: u32 = 0x8000 + 0x21;
    /// 检测到系统直接最小化（未走应用动画）时标记收起状态。
    const WM_MARK_MINIMIZED: u32 = 0x8000 + 0x22;
    /// 收起动画完成后向 nsh 原窗口过程注入一次 F11。
    const WM_TOGGLE_FULLSCREEN: u32 = 0x8000 + 0x23;
    /// 引擎线程向窗口线程投递合成缩放值（wparam 为 f32 位模式）。
    const WM_SET_WINDOW_SCALE: u32 = 0x8000 + 0x24;
    /// F11 的窗口消息与虚拟键值。
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const VK_F11: usize = 0x7A;

    /// 首次可见时缓存的主窗口句柄：隐藏到托盘后宿主窗口仍不可见，
    /// 仅靠标题枚举可能误选 nsh 的隐形宿主窗口。
    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    /// 是否已接管主窗口过程并关闭 DWM 原生过渡。
    static MAIN_HOOKS_INSTALLED: AtomicBool = AtomicBool::new(false);
    /// 被替换的主窗口原窗口过程。
    static MAIN_OLD_PROC: AtomicIsize = AtomicIsize::new(0);
    /// 应用自身正在调用 `ShowWindow(SW_MINIMIZE)` 时置位，避免被误判为系统直接最小化。
    static MAIN_SELF_MINIMIZING: AtomicBool = AtomicBool::new(false);
    /// 枚举当前进程主窗口时的中间状态。
    struct MainWindowSearch {
        pid: u32,
        found: Option<HWND>,
    }

    /// 枚举顶层窗口，优先匹配当前进程的可见主窗口标题。
    unsafe extern "system" fn enum_main_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam 由 find_main_window 传入，指向 EnumWindows 调用期间存活的栈上搜索状态。
        let search = &mut *(lparam.0 as *mut MainWindowSearch);
        // SAFETY: hwnd 由 EnumWindows 提供；只调用窗口查询 API，不取得所有权。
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
        // 只接受当前可见窗口（最小化时仍视为可见），隐藏的 nsh 宿主窗口不能当主窗口。
        // SAFETY: hwnd 来自 EnumWindows，查询可见性无副作用。
        if unsafe { IsWindowVisible(hwnd).as_bool() } {
            search.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }

    /// 枚举当前进程所有同名顶层窗口（含 nsh 隐藏宿主窗口与可见主窗口），供托盘钩子安装。
    pub(crate) fn hook_windows_raw() -> Vec<isize> {
        struct HookSearch {
            pid: u32,
            windows: Vec<isize>,
        }
        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: lparam 指向 EnumWindows 调用期间存活的栈上搜索状态。
            let search = &mut *(lparam.0 as *mut HookSearch);
            let mut title = [0u16; 256];
            // SAFETY: title 为固定长度可写缓冲区；GetWindowTextW 只写入该缓冲区。
            let copied = unsafe { GetWindowTextW(hwnd, &mut title) };
            if copied <= 0 {
                return BOOL(1);
            }
            if String::from_utf16_lossy(&title[..copied as usize]) != WINDOW_TITLE {
                return BOOL(1);
            }
            let mut pid = 0u32;
            // SAFETY: pid 为有效栈上引用；只查询窗口所属进程。
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid == search.pid {
                search.windows.push(hwnd.0 as isize);
            }
            BOOL(1)
        }
        let mut search = HookSearch {
            // SAFETY: GetCurrentProcessId 只返回当前进程 ID。
            pid: unsafe { GetCurrentProcessId() },
            windows: Vec::new(),
        };
        // SAFETY: lparam 指向栈上 search；回调仅在枚举期间调用。
        let _ = unsafe {
            EnumWindows(
                Some(collect),
                LPARAM((&mut search as *mut HookSearch) as isize),
            )
        };
        search.windows
    }

    /// 查找当前进程的启动器主窗口，避免多实例时命中其他实例。
    fn find_main_window() -> Option<HWND> {
        let cached = MAIN_HWND.load(Ordering::Acquire);
        if cached != 0 {
            let hwnd = HWND(cached as *mut std::ffi::c_void);
            // SAFETY: 缓存句柄来自当前进程主窗口；IsWindow 只查询有效性。
            if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                return Some(hwnd);
            }
        }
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
        let window = search.found?;
        MAIN_HWND.store(window.0 as isize, Ordering::Release);
        Some(window)
    }

    /// 隐藏主窗口到系统托盘（仅保留托盘小图标，不占任务栏窗口）。
    pub(crate) fn hide_main_window() {
        if let Some(hwnd) = find_main_window() {
            // SAFETY: hwnd 来自当前进程有效窗口句柄，ShowWindow(SW_HIDE) 只隐藏该窗口。
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    /// 返回主窗口的原始句柄值，供托盘钩子安装使用。
    pub(crate) fn main_window_raw() -> Option<isize> {
        find_main_window().map(|hwnd| hwnd.0 as isize)
    }

    /// 主窗口当前是否隐藏或处于最小化状态。
    pub(crate) fn window_hidden_or_iconic() -> bool {
        let Some(hwnd) = find_main_window() else {
            return false;
        };
        // SAFETY: hwnd 为当前进程主窗口；只查询可见性与最小化状态。
        unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() }
    }

    /// 把主窗口最小化到任务栏（已由界面播放完收起动画后调用）。
    pub(crate) fn minimize_main_window() {
        if let Some(hwnd) = find_main_window() {
            MAIN_SELF_MINIMIZING.store(true, Ordering::Release);
            // SAFETY: hwnd 来自当前进程有效主窗口；SW_MINIMIZE 只最小化该窗口。
            unsafe {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            MAIN_SELF_MINIMIZING.store(false, Ordering::Release);
        }
    }

    /// 从最小化/托盘恢复并前置主窗口。
    pub(crate) fn show_main_window() {
        if let Some(hwnd) = find_main_window() {
            // SAFETY: 句柄来自当前进程有效窗口；以下调用只恢复显示并请求前置。
            unsafe {
                let command = if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                let _ = ShowWindow(hwnd, command);
                force_foreground(hwnd);
            }
        }
    }

    /// 将已可见的主窗口强制前置到前台（不改变显示/最小化状态）。
    pub(crate) fn focus_main_window() {
        if let Some(hwnd) = find_main_window() {
            force_foreground(hwnd);
        }
    }

    /// 把任意本进程窗口置于前台；通过附加前台线程输入队列绕过前台锁限制。
    fn force_foreground(hwnd: HWND) {
        // SAFETY: 句柄来自当前进程有效窗口；只请求前置与焦点。
        unsafe {
            let foreground = GetForegroundWindow();
            let fg_thread = GetWindowThreadProcessId(foreground, None);
            let current_thread = GetCurrentThreadId();
            let attached = fg_thread != 0
                && fg_thread != current_thread
                && AttachThreadInput(current_thread, fg_thread, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(current_thread, fg_thread, false);
            }
        }
    }

    /// 按标题查找当前进程的顶层窗口，避免命中其他实例。
    pub(crate) fn find_window_raw(title: &str) -> Option<isize> {
        struct TitleSearch {
            pid: u32,
            title: String,
            found: Option<isize>,
        }
        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: lparam 指向 EnumWindows 调用期间存活的栈上搜索状态。
            let search = &mut *(lparam.0 as *mut TitleSearch);
            if search.found.is_some() {
                return BOOL(0);
            }
            let mut buffer = [0u16; 256];
            // SAFETY: buffer 为固定长度可写缓冲区；GetWindowTextW 只读取 hwnd 并写入该缓冲区。
            let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
            if copied <= 0 {
                return BOOL(1);
            }
            if String::from_utf16_lossy(&buffer[..copied as usize]) != search.title {
                return BOOL(1);
            }
            let mut pid = 0u32;
            // SAFETY: pid 为有效栈上引用；只查询窗口所属进程。
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid == search.pid {
                search.found = Some(hwnd.0 as isize);
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut search = TitleSearch {
            // SAFETY: GetCurrentProcessId 只返回当前进程 ID。
            pid: unsafe { GetCurrentProcessId() },
            title: title.to_owned(),
            found: None,
        };
        // SAFETY: lparam 指向栈上 search；回调仅在枚举期间调用。
        let _ = unsafe {
            EnumWindows(
                Some(collect),
                LPARAM((&mut search as *mut TitleSearch) as isize),
            )
        };
        search.found
    }

    /// 把指定本进程窗口置于前台。
    pub(crate) fn bring_window_to_front(raw: isize) {
        force_foreground(HWND(raw as *mut std::ffi::c_void));
    }
}

#[cfg(not(windows))]
mod platform {
    /// 非 Windows 平台暂无隐藏到托盘的窗口入口。
    pub(crate) fn hide_main_window() {}
    /// 非 Windows 平台暂无主窗口句柄查询入口。
    pub(crate) fn main_window_raw() -> Option<isize> {
        None
    }
    /// 非 Windows 平台下可供托盘钩子安装的窗口为空。
    pub(crate) fn hook_windows_raw() -> Vec<isize> {
        Vec::new()
    }
    /// 非 Windows 平台暂无原生窗口恢复入口。
    pub(crate) fn show_main_window() {}
    /// 非 Windows 平台暂无窗口前置入口。
    pub(crate) fn focus_main_window() {}
    /// 非 Windows 平台暂无按标题查找窗口入口。
    pub(crate) fn find_window_raw(_title: &str) -> Option<isize> {
        None
    }
    /// 非 Windows 平台暂无窗口前置入口。
    pub(crate) fn bring_window_to_front(_raw: isize) {}
    /// 非 Windows 平台主窗口不会隐藏或最小化。
    pub(crate) fn window_hidden_or_iconic() -> bool {
        false
    }
    /// 非 Windows 平台暂无窗口最小化入口。
    pub(crate) fn minimize_main_window() {}
    /// 非 Windows 平台无需接管系统窗口过渡。
    pub(crate) fn prepare_main_window_animation() {}
    /// 非 Windows 平台暂无全屏切换入口。
    pub(crate) fn toggle_main_fullscreen() {}
    /// 非 Windows 平台暂无合成缩放入口。
    pub(crate) fn set_window_scale(_scale: f32) {}
}

/// 把指定本进程窗口置于前台。
pub(crate) use platform::bring_window_to_front;
/// 按标题查找当前进程顶层窗口。
pub(crate) use platform::find_window_raw;
/// 将已可见主窗口强制前置到前台。
pub(crate) use platform::focus_main_window;
/// 隐藏主窗口到系统托盘。
pub(crate) use platform::hide_main_window;
/// 列出同名顶层窗口句柄（含 nsh 宿主窗口），供托盘钩子安装。
pub(crate) use platform::hook_windows_raw;
/// 返回主窗口的原始句柄值。
pub(crate) use platform::main_window_raw;
/// 把主窗口最小化到任务栏。
pub(crate) use platform::minimize_main_window;
/// 关闭 DWM 原生过渡并接管系统最小化/恢复动画。
pub(crate) use platform::prepare_main_window_animation;
/// 从最小化恢复并前置主窗口。
pub(crate) use platform::show_main_window;
/// 主窗口切换全屏。
pub(crate) use platform::toggle_main_fullscreen;
pub(crate) use platform::window_hidden_or_iconic;
