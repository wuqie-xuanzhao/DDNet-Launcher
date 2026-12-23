//! 设置页「界面外观」分区：面板毛玻璃与不透明度独立控制。

use super::{settings_section, update_draft};
use crate::ui::state::{SettingsDraft, UiCtx};
use crate::ui::theme::*;
use nsh_base::{slider, SliderValue};
use nsh_core::prelude::*;

/// 滑块字段配置：标签、说明与读写草稿字段的访问器。
struct SliderField {
    /// 字段标题。
    label: &'static str,
    /// 字段说明。
    hint: &'static str,
    /// 读取 0–100 百分比。
    getter: fn(&SettingsDraft) -> u8,
    /// 写回 0–100 百分比。
    setter: fn(&mut SettingsDraft, u8),
}

/// 设置页「界面外观」分区。
pub(crate) fn appearance_section(ctx: &UiCtx) -> View {
    let blur_toggle = dynamic({
        let ctx = ctx.clone();
        move || -> Vec<AnyElement> {
            let checked = ctx.settings_draft.get().panel_appearance.blur;
            let ctx_toggle = ctx.clone();
            vec![toggle_row(
                "系统毛玻璃",
                "在面板背景下方叠加 Windows 11 系统模糊；关闭后仍可独立设置面板背景与毛玻璃不透明度。",
                checked,
                move || {
                    let next = !ctx_toggle
                        .settings_draft
                        .get_untracked()
                        .panel_appearance
                        .blur;
                    update_draft(&ctx_toggle, |draft| draft.panel_appearance.blur = next);
                },
            )
            .into_element()]
        }
    });
    settings_section(
        "界面外观",
        "面板使用托盘菜单同款半透明深色背景；毛玻璃与面板背景不透明度相互独立，改动在设置页实时预览，保存后生效。",
        view()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(blur_toggle)
            .child(appearance_slider(
                ctx,
                SliderField {
                    label: "毛玻璃不透明度",
                    hint: "控制系统毛玻璃的强度；关闭毛玻璃后该值保留但暂不生效。",
                    getter: |draft| draft.panel_appearance.blur_opacity,
                    setter: |draft, value| draft.panel_appearance.blur_opacity = value,
                },
            ))
            .child(appearance_slider(
                ctx,
                SliderField {
                    label: "面板背景不透明度",
                    hint: "控制面板深色背景的不透明度；即使关闭毛玻璃也可以单独调整。",
                    getter: |draft| draft.panel_appearance.opacity,
                    setter: |draft, value| draft.panel_appearance.opacity = value,
                },
            )),
    )
}

/// 绑定到 `SettingsDraft` 百分比字段（0–100）的滑块行。
fn appearance_slider(ctx: &UiCtx, field: SliderField) -> View {
    const TRACK_WIDTH: f32 = 360.0;
    let getter = field.getter;
    let setter = field.setter;
    let ctx_value = ctx.clone();
    let ctx_control = ctx.clone();
    let ctx_write = ctx.clone();
    let control = slider()
        .value(move || {
            let current = getter(&ctx_control.settings_draft.get());
            Some(SliderValue::Single(current as f64))
        })
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .accessibility_label(field.label)
        .w(px(TRACK_WIDTH))
        .track_style(move |s| s.w(px(TRACK_WIDTH)).h(px(24.0)).justify_center())
        .indicator_style(|s| s.h(px(6.0)).rounded_full().bg(BG_DEEP))
        .range_style(|s| s.rounded_full().bg(ACCENT))
        .thumb_style(|s| s.size(px(16.0)).rounded_full().bg(ACCENT))
        .on_change(move |value: &SliderValue| {
            let SliderValue::Single(raw) = *value else {
                return;
            };
            let next = raw.round().clamp(0.0, 100.0) as u8;
            update_draft(&ctx_write, |draft| setter(draft, next));
        });
    view()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .child(t_body(field.label, 12.0).text_color(TEXT))
                .child(
                    text(move || {
                        format_percent(getter(&ctx_value.settings_draft.get()) as f32 / 100.0)
                    })
                    .font_family(FONT_MONO)
                    .text_size(px(12.0))
                    .text_color(TEXT_SOFT),
                ),
        )
        .child(control)
        .child(t_dim(field.hint, 10.5))
}
