//! 面板表面：背景模糊/系统亚克力/纯色三种背景材质 + 各模式独立不透明度。

use super::state::{Page, UiCtx, UiPhase};
use super::theme::*;
use crate::panel_appearance::{PanelAppearanceSettings, PanelBackdropMode};
use nsh_core::prelude::*;
use nsh_core::WindowsBackdrop;

/// 面板表面外观参数（已归一化到 0.0–1.0）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelAppearance {
    /// 当前背景材质模式。
    pub mode: PanelBackdropMode,
    /// 当前模式对应的不透明度（0.0–1.0）。
    pub opacity: f32,
}

/// 当前生效的面板外观：设置页实时预览草稿，其余界面使用已保存设置。
fn effective_panel_appearance(ctx: &UiCtx) -> PanelAppearanceSettings {
    let editing = ctx.phase.get() == UiPhase::Main && ctx.page.get() == Page::Settings;
    if editing {
        ctx.settings_draft.get().panel_appearance
    } else {
        ctx.snapshot.get().settings.panel_appearance
    }
}

/// 读取当前生效的面板外观。
pub(crate) fn panel_appearance(ctx: &UiCtx) -> PanelAppearance {
    let appearance = effective_panel_appearance(ctx).normalized();
    PanelAppearance {
        mode: appearance.mode,
        opacity: appearance.active_opacity() as f32 / 100.0,
    }
}

/// 面板底色叠层不透明度。
///
/// - 背景模糊：系统 host backdrop 负责模糊，底色保持较低浓度以保留毛玻璃通透感；
/// - 亚克力：在系统模糊上叠更浓的主题底色，避免明亮桌面把深色主题洗成浅灰；
/// - 关闭：沿用原始不透明度语义。
fn panel_tint_opacity(look: PanelAppearance) -> f32 {
    let opacity = look.opacity.clamp(0.0, 1.0);
    match look.mode {
        PanelBackdropMode::Blur => 0.08 + 0.84 * opacity,
        PanelBackdropMode::Acrylic => 0.14 + 0.74 * opacity.powf(0.42),
        PanelBackdropMode::Off => opacity,
    }
}

/// 为面板容器补齐半透明底色与系统背景模糊层。
///
/// 所有背景材质都由 Windows 11 原生 host backdrop brush 在面板区域内完成，
/// 不截屏、不写窗口展示亲和性：背景稳定不闪烁，截图/录屏工具可正常捕获窗口。
/// 面板上只铺纯色半透明底色，避免低透明度渐变产生量化条纹。
pub(crate) fn with_panel_surface(container: View, ctx: &UiCtx) -> View {
    let ctx_backdrop = ctx.clone();
    let ctx_tint = ctx.clone();
    container
        .relative()
        .overflow_hidden()
        .bg(TRANSPARENT)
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
                    let mode = panel_appearance(&ctx_backdrop).mode;
                    (mode != PanelBackdropMode::Off).then(WindowsBackdrop::default)
                }),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .rounded_3xl()
                .pointer_events(PointerEvents::None)
                .bg(move || {
                    let look = panel_appearance(&ctx_tint);
                    SURFACE_BASE.opacity(panel_tint_opacity(look))
                }),
        )
}
