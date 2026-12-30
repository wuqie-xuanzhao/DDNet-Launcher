//! UI 线程活动上下文与无 ctx 的托盘/窗口操作入口。

use super::UiCtx;
use std::cell::RefCell;

thread_local! {
    /// 当前 UI 线程的活动上下文，供托盘退出等无 ctx 入口播放出场动画。
    static ACTIVE_CTX: RefCell<Option<UiCtx>> = const { RefCell::new(None) };
}

/// 注册当前 UI 上下文，供托盘等入口触发退出动画。
pub(crate) fn register_active_ctx(ctx: UiCtx) {
    ACTIVE_CTX.with(|slot| *slot.borrow_mut() = Some(ctx));
}

/// 播放退出动画后退出应用；没有活动上下文时直接退出。
pub(crate) fn quit_active_app() {
    let ctx = ACTIVE_CTX.with(|slot| slot.borrow().clone());
    if let Some(ctx) = ctx {
        ctx.quit_with_animation();
    } else {
        crate::ui::window_ops::quit_app();
    }
}

/// 从托盘或任务栏恢复主窗口；隐藏/最小化时播放展开动画。
pub(crate) fn show_active_window() {
    let ctx = ACTIVE_CTX.with(|slot| slot.borrow().clone());
    if let Some(ctx) = ctx {
        ctx.restore_window();
    } else {
        crate::ui::window_ops::show_main_window();
    }
}
