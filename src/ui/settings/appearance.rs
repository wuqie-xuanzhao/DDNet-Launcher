//! 设置页「界面外观」分区：背景材质模式切换与各模式独立不透明度。

use super::{
    draft_changed, field_dirty, setting_label_marked, setting_note, setting_row_layout,
    settings_group, update_draft,
};
use crate::panel_appearance::PanelBackdropMode;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_base::{slider, SliderValue};
use nsh_core::prelude::*;

/// 外观滑块的轨道宽度。
const SLIDER_WIDTH: f32 = 220.0;
/// 分段控件宽度。
const MODE_SEGMENT_WIDTH: f32 = 300.0;
/// 百分比数值标签宽度。
const SLIDER_VALUE_WIDTH: f32 = 40.0;

/// 设置页「界面外观」分区。
pub(crate) fn appearance_section(ctx: &UiCtx) -> View {
    let main_group = settings_group(
        "主题与玻璃",
        vec![backdrop_mode_row(ctx), appearance_slider_row(ctx)],
    );
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(main_group)
        .child(setting_note(
            "背景模糊与亚克力均使用 Windows 11 原生 host backdrop 模糊；亚克力叠加更浓的主题着色。三种模式分别保存各自的玻璃浓度/不透明度，改动在设置页实时预览、保存后生效。",
        ))
}

/// 背景材质模式分段切换行：背景模糊 / 亚克力 / 无。
fn backdrop_mode_row(ctx: &UiCtx) -> View {
    let ctx_row = ctx.clone();
    view().w_full().child(dynamic(move || -> Vec<AnyElement> {
        let current = ctx_row.settings_draft.get().panel_appearance.mode;
        let items: Vec<SegmentedItem> = PanelBackdropMode::ALL
            .iter()
            .map(|&mode| {
                let ctx_click = ctx_row.clone();
                let label = mode.label();
                let on_press: Box<dyn Fn()> = Box::new(move || {
                    update_draft(&ctx_click, |draft| {
                        draft.panel_appearance.mode = mode;
                    });
                });
                (label, mode == current, on_press)
            })
            .collect();
        let control = segmented_control(MODE_SEGMENT_WIDTH, items);
        let dirty = field_dirty(&ctx_row, |draft| draft.panel_appearance.mode);
        vec![setting_row_layout(
            setting_label_marked(
                "背景模式",
                "背景模糊为系统原生毛玻璃；亚克力叠加更浓的主题着色；无则关闭背景效果。",
                dirty,
            ),
            control,
        )
        .into_element()]
    }))
}

/// 当前模式对应的不透明度标签、说明与未保存标记。
fn opacity_label(ctx: &UiCtx) -> View {
    let ctx_title = ctx.clone();
    let ctx_hint = ctx.clone();
    let dirty = draft_changed(ctx, |draft, saved| {
        let mode = draft.panel_appearance.mode;
        draft.panel_appearance.opacity_for(mode) != saved.panel_appearance.opacity_for(mode)
    });
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .child(
                    text(
                        move || match ctx_title.settings_draft.get().panel_appearance.mode {
                            PanelBackdropMode::Off => "不透明度",
                            PanelBackdropMode::Blur | PanelBackdropMode::Acrylic => "玻璃浓度",
                        },
                    )
                    .font_family(FONT_BODY)
                    .text_size(px(14.0))
                    .text_color(TEXT)
                    .font_weight(FontWeight::MEDIUM),
                )
                .child(dynamic(move || -> Vec<AnyElement> {
                    if dirty() {
                        vec![view()
                            .size(px(6.0))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(ACCENT)
                            .into_element()]
                    } else {
                        Vec::new()
                    }
                })),
        )
        .child(dynamic(move || -> Vec<AnyElement> {
            let hint = match ctx_hint.settings_draft.get().panel_appearance.mode {
                PanelBackdropMode::Blur => {
                    "控制毛玻璃面板底色的深浅；越低越通透，越高越接近不透明。"
                }
                PanelBackdropMode::Acrylic => {
                    "控制亚克力面板底色的深浅；越低越通透，越高越接近不透明。"
                }
                PanelBackdropMode::Off => {
                    "背景效果已关闭，仅保留纯色面板底色；数值越高越接近不透明。"
                }
            };
            vec![t_dim(hint, 11.5).into_element()]
        }))
}

/// 绑定到当前背景模式不透明度（0–100）的内联滑块行。
fn appearance_slider_row(ctx: &UiCtx) -> View {
    let ctx_value = ctx.clone();
    let ctx_control = ctx.clone();
    let ctx_write = ctx.clone();
    let control = slider()
        .value(move || {
            let draft = ctx_control.settings_draft.get();
            let current = draft.panel_appearance.active_opacity();
            Some(SliderValue::Single(current as f64))
        })
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .accessibility_label("背景不透明度")
        .w(px(SLIDER_WIDTH))
        .track_style(move |s| s.w(px(SLIDER_WIDTH)).h(px(24.0)).justify_center())
        .indicator_style(|s| s.h(px(6.0)).rounded_full().bg(BG_DEEP))
        .range_style(|s| s.rounded_full().bg(ACCENT))
        .thumb_style(|s| s.size(px(16.0)).rounded_full().bg(ACCENT))
        .on_change(move |value: &SliderValue| {
            let SliderValue::Single(raw) = *value else {
                return;
            };
            let next = raw.round().clamp(0.0, 100.0) as u8;
            let mode = ctx_write
                .settings_draft
                .get_untracked()
                .panel_appearance
                .mode;
            update_draft(&ctx_write, |draft| {
                draft.panel_appearance.set_opacity_for(mode, next);
            });
        });
    let value_text = text(move || {
        let value = ctx_value
            .settings_draft
            .get()
            .panel_appearance
            .active_opacity();
        format_percent(value as f32 / 100.0)
    })
    .font_family(FONT_MONO)
    .text_size(px(12.0))
    .text_color(TEXT_SOFT);
    setting_row_layout(
        opacity_label(ctx),
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(control)
            .child(
                view()
                    .w(px(SLIDER_VALUE_WIDTH))
                    .justify_end()
                    .child(value_text),
            ),
    )
}
