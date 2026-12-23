//! 面板表面：可调不透明度的半透明深色背景 + 独立的 Windows 系统毛玻璃层。

use super::state::{Page, UiCtx, UiPhase};
use super::theme::SURFACE_BASE;
use nsh_core::prelude::*;
use nsh_core::WindowsBackdrop;

/// 面板表面外观参数（已归一化到 0.0–1.0）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelAppearance {
    /// 是否启用系统毛玻璃。
    pub blur: bool,
    /// 毛玻璃层强度。
    pub blur_opacity: f32,
    /// 面板背景不透明度。
    pub opacity: f32,
}

/// 读取当前生效的面板外观：设置页实时预览草稿，其余界面使用已保存设置。
pub(crate) fn panel_appearance(ctx: &UiCtx) -> PanelAppearance {
    let editing = ctx.phase.get() == UiPhase::Main && ctx.page.get() == Page::Settings;
    let appearance = if editing {
        ctx.settings_draft.get().panel_appearance
    } else {
        ctx.snapshot.get().settings.panel_appearance
    };
    let (blur, blur_opacity, opacity) =
        (appearance.blur, appearance.blur_opacity, appearance.opacity);
    PanelAppearance {
        blur,
        blur_opacity: blur_opacity.min(100) as f32 / 100.0,
        opacity: opacity.min(100) as f32 / 100.0,
    }
}

/// 返回读取面板外观的响应式闭包，供 `with_panel_surface` 绑定到视图属性。
pub(crate) fn panel_look(ctx: &UiCtx) -> impl Fn() -> PanelAppearance + Clone + 'static {
    let ctx = ctx.clone();
    move || panel_appearance(&ctx)
}

/// 为面板容器补齐半透明背景与系统毛玻璃层。
///
/// 背景与毛玻璃相互独立：关闭毛玻璃后背景不透明度仍然生效；毛玻璃层按自身
/// 不透明度叠加在面板背景下方，不会影响面板内文字与卡片的显示。
pub(crate) fn with_panel_surface(
    container: View,
    look: impl Fn() -> PanelAppearance + Clone + 'static,
) -> View {
    let look_bg = look.clone();
    let look_backdrop = look.clone();
    let look_opacity = look;
    container
        .relative()
        .bg(move || SURFACE_BASE.alpha(look_bg().opacity))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .rounded_3xl()
                .pointer_events(PointerEvents::None)
                .windows_backdrop(move || {
                    let look = look_backdrop();
                    (look.blur && look.blur_opacity > 0.0).then(WindowsBackdrop::default)
                })
                .opacity(move || look_opacity().blur_opacity),
        )
}
