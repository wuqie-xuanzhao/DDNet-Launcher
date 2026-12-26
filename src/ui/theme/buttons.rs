//! 语义按钮组件：主按钮、描边按钮、紧凑按钮、危险按钮与弱化文字按钮。

use super::{
    ButtonElement, ACCENT, ACCENT_HOVER, ACCENT_TINT, BG_DEEP, BORDER, BORDER_STRONG, BORDER_WIDTH,
    FOCUS_RING_WIDTH, FONT_BODY, INK, MOTION_FAST, MUTED, PANEL_ALT, PANEL_HOVER, RED, RED_HOVER,
    RED_LINE, RED_TINT, TEXT, TINT_0A,
};
use nsh_base::button;
use nsh_core::prelude::*;

/// 实心胶囊主按钮（语义 Button，带键盘激活与焦点环）。
pub(crate) fn btn_primary<L: IntoElement>(
    label: L,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(22.0))
        .rounded_full()
        .bg(ACCENT)
        .text_color(INK)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(ACCENT_HOVER))
        .active(|s| s.bg(ACCENT_HOVER).scale(0.98))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 主按钮禁用/加载态。
pub(crate) fn btn_primary_disabled<L: IntoElement>(label: L) -> ButtonElement {
    button()
        .disabled(true)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(22.0))
        .rounded_full()
        .bg(ACCENT_TINT)
        .text_color(MUTED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

/// 深色描边胶囊次按钮。
pub(crate) fn btn_secondary<L: IntoElement>(
    label: L,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(PANEL_ALT)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.bg(PANEL_HOVER))
        .active(|s| s.bg(PANEL_HOVER).scale(0.98))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 次按钮禁用/加载态。
pub(crate) fn btn_secondary_disabled<L: IntoElement>(label: L) -> ButtonElement {
    button()
        .disabled(true)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(BG_DEEP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .text_color(MUTED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

/// 紧凑描边胶囊按钮（存储分析行内操作与摘要动作）。
pub(crate) fn btn_compact<L: IntoElement>(
    label: L,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(36.0))
        .px(px(14.0))
        .rounded_full()
        .bg(PANEL_ALT)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(12.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.bg(PANEL_HOVER))
        .active(|s| s.bg(PANEL_HOVER).scale(0.97))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 紧凑描边胶囊按钮禁用态。
pub(crate) fn btn_compact_disabled<L: IntoElement>(label: L) -> ButtonElement {
    button()
        .disabled(true)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(36.0))
        .px(px(14.0))
        .rounded_full()
        .bg(BG_DEEP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .text_color(MUTED)
        .text_size(px(12.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

/// 危险操作按钮（红色描边）。
pub(crate) fn btn_danger<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(RED_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(RED_LINE)
        .text_color(RED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(RED_HOVER))
        .active(|s| s.scale(0.98))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 弱化文字按钮。
pub(crate) fn btn_quiet<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(36.0))
        .px(px(14.0))
        .rounded_full()
        .text_color(MUTED)
        .text_size(px(12.5))
        .font_family(FONT_BODY)
        .hover(|s| s.bg(TINT_0A).text_color(TEXT))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 弱化文字按钮禁用/加载态。
pub(crate) fn btn_quiet_disabled<L: IntoElement>(label: L) -> ButtonElement {
    button()
        .disabled(true)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(36.0))
        .px(px(14.0))
        .rounded_full()
        .text_color(MUTED)
        .text_size(px(12.5))
        .font_family(FONT_BODY)
        .child(label)
}
