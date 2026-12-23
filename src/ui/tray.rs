//! 系统托盘：正图标、左键恢复主窗口，以及自绘圆角上下文菜单（图标 + 分隔线）。
//!
//! nsh 0.10.1 的托盘菜单走 Win32 原生 `TrackPopupMenuEx`，无法调整圆角、行高、图标与悬停样式；
//! 这里保留 nsh 的托盘图标注册与左键事件，通过子类化 nsh 隐藏宿主窗口截获 `WM_NSH_TRAY` 的右键消息，
//! 再用 nsh 窗口绘制与主界面一致的紧凑菜单。

use nsh_core::element::desktop::{set_tray, tray};
use nsh_core::element::ImageSrc;

/// 托盘图标源边长（像素）；由 assets/icon.png 生成，覆盖到 400% 缩放的托盘物理像素。
const TRAY_ICON_SIDE: u32 = 256;
/// 直通 RGBA 像素（由 assets/icon.png 缩放到 256×256）。
const TRAY_ICON_RGBA: &[u8] = include_bytes!("../../assets/tray_icon.rgba");

/// 安装系统托盘图标，便于从任务栏右侧恢复主窗口或退出启动器。
/// Windows 托盘槽位固定为 16 逻辑像素，nsh 会按当前 DPI 的物理像素缩放此高分辨率源。
pub(crate) fn install_tray() {
    set_tray(
        tray()
            .icon(ImageSrc::rgba(
                TRAY_ICON_SIDE,
                TRAY_ICON_SIDE,
                TRAY_ICON_RGBA,
            ))
            .tooltip("DDNet Launcher")
            .on_click(|_| crate::ui::state::show_active_window()),
    );
}

/// 驱动托盘菜单钩子安装与右键待处理事件；由界面 40ms 事件循环调用。
pub(crate) fn poll_menu() {
    platform::poll_menu();
}

/// 返回托盘图标屏幕中心点（物理像素），用于最小化/恢复动画定位。
pub(crate) fn tray_icon_point() -> Option<(i32, i32)> {
    platform::tray_icon_point()
}

#[cfg(not(windows))]
mod platform {
    /// 非 Windows 平台暂无自绘托盘菜单。
    pub(crate) fn poll_menu() {}
    /// 非 Windows 平台暂无托盘图标坐标。
    pub(crate) fn tray_icon_point() -> Option<(i32, i32)> {
        None
    }
}

#[cfg(windows)]
mod platform {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
    use std::time::Duration;

    use nsh_core::desktop::{WindowAttributes, WindowKind, WindowPosition};
    use nsh_core::element::desktop::{open_window, window as app_window, WindowRef};
    use nsh_core::geometry::{point, px};
    use nsh_core::prelude::*;
    use nsh_platform_windows::windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER},
            WindowsAndMessaging::{
                CallWindowProcW, DefWindowProcW, GetCursorPos, GetForegroundWindow,
                GetSystemMetrics, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, GWLP_WNDPROC,
                SM_CXSCREEN, SM_CYSCREEN, WNDPROC,
            },
        },
    };

    use crate::ui::icons::{icon, Icon};
    use crate::ui::theme::*;

    /// nsh 托盘回调消息（nsh-platform-windows 内部 `WM_APP + 6`）。
    const TRAY_MESSAGE: u32 = 0x8006;
    /// NOTIFYICON_VERSION_4 的右键/上下文菜单事件值 `WM_CONTEXTMENU`。
    const TRAY_CONTEXT_MENU: u32 = 0x007B;
    /// 自绘菜单窗口 id；同一时间只打开一个。
    const MENU_WINDOW_ID: &str = "tray-menu";
    /// 菜单窗口总尺寸（含透明投影留白）。
    const MENU_WINDOW_WIDTH: f32 = 296.0;
    /// 菜单窗口总高度（含透明投影留白）。
    const MENU_WINDOW_HEIGHT: f32 = 170.0;
    /// 透明留白（点），让圆角面板阴影能画在窗口内。
    const MENU_SHADOW_PAD: f32 = 32.0;
    /// 菜单窗口标题，同时用于定位刚创建的菜单窗口。
    const MENU_WINDOW_TITLE: &str = "DDNet Launcher 托盘菜单";

    /// 被替换的 nsh 托盘宿主窗口原窗口过程（仅宿主窗口一个，跨线程读写）。
    static OLD_PROC: AtomicIsize = AtomicIsize::new(0);
    static HOOKS_INSTALLED: AtomicBool = AtomicBool::new(false);
    static MENU_PENDING: AtomicBool = AtomicBool::new(false);
    /// 刚打开的菜单需要按实际像素尺寸重新定位并抢到前台。
    static POSITION_PENDING: AtomicBool = AtomicBool::new(false);
    static CURSOR_X: AtomicI32 = AtomicI32::new(0);
    static CURSOR_Y: AtomicI32 = AtomicI32::new(0);
    /// 当前托盘菜单窗口句柄，用于监听前台焦点变化并播放收起动画。
    static OPEN_MENU_RAW: AtomicIsize = AtomicIsize::new(0);

    /// 托盘菜单运行态：窗口句柄与四个动画值（缩放/透明度各分入场、出场，形成复合动效）。
    #[derive(Clone)]
    struct MenuRuntime {
        window: WindowRef,
        exit_scale: AnimatedValue,
        exit_alpha: AnimatedValue,
        closing: Rc<Cell<bool>>,
    }

    thread_local! {
        static MENU_RUNTIME: RefCell<Option<MenuRuntime>> = const { RefCell::new(None) };
    }

    /// 宿主窗口子类过程：拦截托盘右键消息并延后到事件循环中打开自绘菜单。
    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == TRAY_MESSAGE {
            let event = (lparam.0 as u32) & 0xFFFF;
            if event == TRAY_CONTEXT_MENU {
                let mut cursor = POINT::default();
                // SAFETY: cursor 是本函数栈上可写的 POINT；GetCursorPos 只写入该缓冲。
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    CURSOR_X.store(cursor.x, Ordering::Release);
                    CURSOR_Y.store(cursor.y, Ordering::Release);
                }
                MENU_PENDING.store(true, Ordering::Release);
                return LRESULT(0);
            }
        }
        let old = OLD_PROC.load(Ordering::Acquire);
        if old == 0 {
            // SAFETY: 尚未记录旧窗口过程时退回系统默认处理。
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        // SAFETY: old 是从 GWLP_WNDPROC 读出的有效过程指针，类型为 WNDPROC。
        let wrapped: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(old) };
        // SAFETY: 将消息交还给 nsh 原有窗口过程，参数由系统按窗口过程契约传入。
        unsafe { CallWindowProcW(wrapped, hwnd, msg, wparam, lparam) }
    }

    /// 缓存可见主窗口句柄，并给承载托盘的 nsh 宿主窗口安装子类过程；随后处理挂起的右键事件。
    pub(crate) fn poll_menu() {
        // 只有可见主窗口会写入缓存，保证后续「隐藏到托盘」时仍能命中真正的应用窗口。
        let Some(main_raw) = crate::ui::window_ops::main_window_raw() else {
            return;
        };
        if !HOOKS_INSTALLED.load(Ordering::Acquire) {
            // 托盘图标注册在 nsh 隐藏宿主窗口上；只子类化宿主窗口，避免触碰应用主窗口过程。
            let host = crate::ui::window_ops::hook_windows_raw()
                .into_iter()
                .find(|raw| *raw != main_raw);
            if let Some(raw) = host {
                let hwnd = HWND(raw as *mut c_void);
                // SAFETY: raw 来自当前进程顶层窗口枚举；GetWindowLongPtrW 只读取其窗口过程。
                let old = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
                if old != 0 {
                    // SAFETY: 仅在同一进程窗口上替换其窗口过程，旧过程保存后在回调中转发。
                    let previous = unsafe {
                        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, tray_wnd_proc as *const () as isize)
                    };
                    if previous != 0 {
                        OLD_PROC.store(previous, Ordering::Release);
                        HOOKS_INSTALLED.store(true, Ordering::Release);
                    }
                }
            }
        }
        if MENU_PENDING.swap(false, Ordering::AcqRel) {
            let busy = MENU_RUNTIME.with(|slot| slot.borrow().is_some());
            if !busy {
                let cursor_x = CURSOR_X.load(Ordering::Acquire);
                let cursor_y = CURSOR_Y.load(Ordering::Acquire);
                open_tray_menu(cursor_x, cursor_y);
            }
        }
        if POSITION_PENDING.load(Ordering::Acquire) {
            if let Some(raw) = crate::ui::window_ops::find_window_raw(MENU_WINDOW_TITLE) {
                reposition_menu(
                    raw,
                    CURSOR_X.load(Ordering::Acquire),
                    CURSOR_Y.load(Ordering::Acquire),
                );
                POSITION_PENDING.store(false, Ordering::Release);
            }
        }
        // 菜单失去前台时先播放 120ms 收起动画，再真正关闭窗口。
        let open_raw = OPEN_MENU_RAW.load(Ordering::Acquire);
        if open_raw != 0 {
            let hwnd = HWND(open_raw as *mut c_void);
            // SAFETY: open_raw 来自本进程刚创建的菜单窗口；IsWindow 只查询有效性。
            if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                OPEN_MENU_RAW.store(0, Ordering::Release);
                MENU_RUNTIME.with(|slot| *slot.borrow_mut() = None);
            } else {
                // SAFETY: GetForegroundWindow 只读取当前前台窗口句柄。
                let foreground = unsafe { GetForegroundWindow() };
                if foreground.0 as isize != open_raw {
                    let closing = MENU_RUNTIME
                        .with(|slot| slot.borrow().as_ref().is_some_and(|rt| rt.closing.get()));
                    if !closing {
                        hide_menu_then(|| {});
                    }
                }
            }
        }
    }

    /// 在光标上方打开与主界面一致的紧凑圆角菜单，播放缩放 + 透明度复合入场动画。
    fn open_tray_menu(cursor_x: i32, cursor_y: i32) {
        let (x, y) = menu_position(cursor_x, cursor_y);
        let reduced = reduce_motion();
        let enter_scale = animated_value(if reduced { 1.0 } else { 0.97 });
        let enter_alpha = animated_value(if reduced { 1.0 } else { 0.0 });
        let exit_scale = animated_value(1.0);
        let exit_alpha = animated_value(1.0);
        let mut attributes = WindowAttributes::default();
        attributes.transparent = Some(true);
        attributes.shadow = Some(false);
        attributes.resizable = Some(false);
        // 关闭动画由轮询检测失焦后驱动，避免 nsh 默认失焦直接销毁窗口。
        attributes.close_on_blur = Some(false);
        let menu = app_window()
            .id(MENU_WINDOW_ID)
            .kind(WindowKind::Popup)
            .title(MENU_WINDOW_TITLE)
            .default_size(size(px(MENU_WINDOW_WIDTH), px(MENU_WINDOW_HEIGHT)))
            .default_position(WindowPosition::At(point(px(x), px(y))))
            .attributes(attributes)
            .content(move || tray_menu_view(enter_scale, enter_alpha, exit_scale, exit_alpha));
        if let Some(window) = open_window(menu) {
            let closing = Rc::new(Cell::new(false));
            MENU_RUNTIME.with(|slot| {
                *slot.borrow_mut() = Some(MenuRuntime {
                    window: window.clone(),
                    exit_scale,
                    exit_alpha,
                    closing: closing.clone(),
                });
            });
            if !reduced {
                // 等菜单首帧呈现后再启动弹簧：从托盘侧右上角弹出 8pt 并缩放 0.97→1（PCL 动效 token）。
                request_animation_frame(move |_| {
                    if closing.get() {
                        return;
                    }
                    enter_scale.set(0.97);
                    let _ = enter_scale.spring(1.0, paced(spring_reveal()));
                    enter_alpha.set(0.0);
                    let _ = enter_alpha.spring(1.0, paced(spring_reveal()));
                });
            }
            window.focus();
            POSITION_PENDING.store(true, Ordering::Release);
        }
    }

    /// 播放收起动画（1→0.97 缩放 + 下移 8pt + 淡出，130ms ease-in；退场快于入场），结束后关闭菜单。
    fn hide_menu_then(after: impl FnOnce() + 'static) {
        let runtime = MENU_RUNTIME.with(|slot| slot.borrow().clone());
        let Some(rt) = runtime else {
            after();
            return;
        };
        if rt.closing.replace(true) {
            return;
        }
        if reduce_motion() {
            rt.window.close();
            OPEN_MENU_RAW.store(0, Ordering::Release);
            MENU_RUNTIME.with(|slot| *slot.borrow_mut() = None);
            after();
            return;
        }
        rt.exit_scale.set(1.0);
        let _ = rt.exit_scale.timing(0.97, 130.0, Easing::EaseIn);
        rt.exit_alpha.set(1.0);
        let _ = rt.exit_alpha.timing(0.0, 110.0, Easing::EaseIn);
        set_timeout(Duration::from_millis(146), move || {
            rt.window.close();
            OPEN_MENU_RAW.store(0, Ordering::Release);
            MENU_RUNTIME.with(|slot| *slot.borrow_mut() = None);
            after();
        });
    }

    /// 按菜单窗口实际像素尺寸定位到光标上方靠右，并请求前台激活以支持失焦关闭。
    fn reposition_menu(raw: isize, cursor_x: i32, cursor_y: i32) {
        use nsh_platform_windows::windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        };
        let hwnd = HWND(raw as *mut c_void);
        let mut rect = RECT::default();
        // SAFETY: hwnd 来自本进程刚创建的菜单窗口；rect 是有效的栈上输出。
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return;
        }
        let scale = width as f32 / MENU_WINDOW_WIDTH;
        // SAFETY: 仅按坐标查询光标所在显示器。
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: cursor_x,
                    y: cursor_y,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        // SAFETY: info 的 cbSize 已初始化；GetMonitorInfoW 只写入该结构。
        let (left, top, right, bottom) = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        {
            (
                info.rcWork.left,
                info.rcWork.top,
                info.rcWork.right,
                info.rcWork.bottom,
            )
        } else {
            // SAFETY: GetSystemMetrics 只读取系统度量，无指针前置条件。
            let cx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            // SAFETY: 同上，查询主屏高度。
            let cy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
            (0, 0, cx, cy)
        };
        let margin = (8.0 * scale).round() as i32;
        let gap = (4.0 * scale).round() as i32;
        let pad = (MENU_SHADOW_PAD * scale).round() as i32;
        let panel_width = ((MENU_WINDOW_WIDTH - MENU_SHADOW_PAD * 2.0) * scale).round() as i32;
        let panel_height = ((MENU_WINDOW_HEIGHT - MENU_SHADOW_PAD * 2.0) * scale).round() as i32;
        // 水平优先向右展开，右边放不下翻到左侧；
        // 垂直始终优先在光标上方（底部贴近光标），上方空间不足时才落到下方；
        // 最后夹进当前显示器工作区。
        let mut panel_x = cursor_x;
        if panel_x + panel_width > right - margin {
            panel_x = cursor_x - panel_width;
        }
        let mut panel_y = cursor_y - gap - panel_height;
        if panel_y < top + margin {
            panel_y = cursor_y + gap;
        }
        let x = (panel_x - pad).clamp(left + margin, (right - width - margin).max(left + margin));
        let y = (panel_y - pad).clamp(top + margin, (bottom - height - margin).max(top + margin));
        // SAFETY: hwnd 是有效的本进程菜单窗口；仅移动位置，不改变尺寸与层级。
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        crate::ui::window_ops::bring_window_to_front(raw);
        OPEN_MENU_RAW.store(raw, Ordering::Release);
    }

    /// 计算菜单位置（逻辑点）：放在光标上方靠右，并夹在显示器工作区内。
    fn menu_position(cursor_x: i32, cursor_y: i32) -> (f32, f32) {
        // 以光标所在显示器为基准取 DPI 与工作区，避免混合 DPI 多屏下偏移。
        // SAFETY: MonitorFromPoint 只按坐标查询显示器句柄。
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: cursor_x,
                    y: cursor_y,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        let scale = monitor_scale(monitor);
        let (left, top, right, bottom) = monitor_work(monitor, scale);
        let cursor_x = cursor_x as f32 / scale;
        let cursor_y = cursor_y as f32 / scale;
        let panel_width = MENU_WINDOW_WIDTH - MENU_SHADOW_PAD * 2.0;
        let panel_height = MENU_WINDOW_HEIGHT - MENU_SHADOW_PAD * 2.0;
        // 水平优先向右，贴右缘翻到左侧；垂直优先在光标上方，顶部不足才落到下方。
        let mut panel_x = cursor_x;
        if panel_x + panel_width > right - 8.0 {
            panel_x = cursor_x - panel_width;
        }
        let mut panel_y = cursor_y - 4.0 - panel_height;
        if panel_y < top + 8.0 {
            panel_y = cursor_y + 4.0;
        }
        let x = (panel_x - MENU_SHADOW_PAD).clamp(
            left + 8.0,
            (right - MENU_WINDOW_WIDTH - 8.0).max(left + 8.0),
        );
        let y = (panel_y - MENU_SHADOW_PAD).clamp(
            top + 8.0,
            (bottom - MENU_WINDOW_HEIGHT - 8.0).max(top + 8.0),
        );
        (x, y)
    }

    /// 光标所在显示器的 DPI 缩放；取不到时按 100%。
    fn monitor_scale(monitor: HMONITOR) -> f32 {
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        // SAFETY: 两个 DPI 输出均为有效栈上引用；只查询指定显示器的有效 DPI。
        let ok =
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok();
        if ok && dpi_x > 0 {
            dpi_x as f32 / 96.0
        } else {
            1.0
        }
    }

    /// 光标所在显示器工作区（逻辑点），用于把菜单夹在屏幕可见范围内。
    fn monitor_work(monitor: HMONITOR, scale: f32) -> (f32, f32, f32, f32) {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        // SAFETY: info 的 cbSize 已初始化；GetMonitorInfoW 只写入该结构。
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return (
                info.rcWork.left as f32 / scale,
                info.rcWork.top as f32 / scale,
                info.rcWork.right as f32 / scale,
                info.rcWork.bottom as f32 / scale,
            );
        }
        // SAFETY: GetSystemMetrics 只读取系统度量，无指针前置条件。
        let cx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        // SAFETY: 同上，查询主屏高度。
        let cy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        (0.0, 0.0, cx as f32 / scale, cy as f32 / scale)
    }

    /// 查询 nsh 托盘图标矩形中心（物理像素）；托盘图标在隐藏宿主窗口上，uID 固定为 1。
    pub(crate) fn tray_icon_point() -> Option<(i32, i32)> {
        let main = crate::ui::window_ops::main_window_raw()?;
        let host = crate::ui::window_ops::hook_windows_raw()
            .into_iter()
            .find(|raw| *raw != main)?;
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: HWND(host as *mut c_void),
            uID: 1,
            ..Default::default()
        };
        // SAFETY: id 是完整初始化的 NOTIFYICONIDENTIFIER；函数只查询图标矩形。
        let rect = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
        Some(((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2))
    }

    /// 自绘托盘菜单内容：透明留白 + 圆角面板 + 图标行 + 内缩分隔线。
    /// 外层两层包装分别承载入场与出场的缩放/透明度绑定，缩放中心为面板中心。
    fn tray_menu_view(
        enter_scale: AnimatedValue,
        enter_alpha: AnimatedValue,
        exit_scale: AnimatedValue,
        exit_alpha: AnimatedValue,
    ) -> View {
        let enter_slide = enter_scale.interpolate(&[0.97, 1.0], &[8.0, 0.0]);
        let exit_slide = exit_scale.interpolate(&[0.97, 1.0], &[8.0, 0.0]);
        view()
            .size_full()
            .flex()
            .flex_col()
            .origin_top_right()
            .bind_opacity(&enter_alpha)
            .bind_scale(&enter_scale)
            .bind_translate_y(&enter_slide)
            .child(
                view()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bind_opacity(&exit_alpha)
                    .bind_scale(&exit_scale)
                    .bind_translate_y(&exit_slide)
                    .child(
                        view()
                            .size_full()
                            .p(px(MENU_SHADOW_PAD))
                            .flex()
                            .flex_col()
                            .child(
                                view()
                                    .w_full()
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .p(px(6.0))
                                    .rounded(px(18.0))
                                    .bg(SURFACE_BASE.alpha(0.96))
                                    .border_1()
                                    .border_color(BORDER)
                                    .shadow_lg()
                                    .shadow_color(rgba(0x00000080))
                                    .child(menu_row(Icon::Monitor, "显示主窗口", move || {
                                        hide_menu_then(crate::ui::state::show_active_window);
                                    }))
                                    .child(
                                        view()
                                            .w_full()
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .child(view().w_full().h(px(1.0)).bg(rgba(0xffffff14))),
                                    )
                                    .child(menu_row(Icon::Power, "退出启动器", move || {
                                        hide_menu_then(crate::ui::state::quit_active_app);
                                    })),
                            ),
                    ),
            )
    }

    /// 单行菜单项：左侧线条图标 + 紧凑文字 + 悬停高亮。
    fn menu_row(kind: Icon, label: &'static str, on_press: impl Fn() + 'static) -> View {
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(11.0))
            .h(px(42.0))
            .w_full()
            .px(px(12.0))
            .rounded(px(12.0))
            .window_drag(false)
            .on_press(on_press)
            .hover(|s| s.bg(rgba(0xffffff16)))
            .active(|s| s.bg(rgba(0xffffff24)).scale(0.99))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
            .child(icon(kind, 16.0, TEXT_SOFT))
            .child(
                text(label)
                    .font_family(FONT_BODY)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.5))
                    .line_height(px(16.0))
                    .text_color(TEXT),
            )
    }
}
