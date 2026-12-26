//! 存储分析摘要图表：总大小、环形图与分类图例。

use super::{category_color, category_label, format_share};
use crate::service::{StorageAnalysis, StorageCategory};
use crate::ui::theme::*;
use nsh_core::canvas::LineCap;
use nsh_core::prelude::*;

/// 环形图尺寸（逻辑点）。
const DONUT_SIZE: f32 = 132.0;
/// 环形图描边宽度（逻辑点）。
const DONUT_STROKE: f32 = 18.0;

/// 左侧总大小列。
pub(super) fn total_column(total_bytes: u64) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w(px(132.0))
        .flex_shrink_0()
        .child(t_dim("总大小", 11.5))
        .child(t_title(format_bytes(total_bytes), 28.0).number_of_lines(1u32))
}

/// 用原生 Canvas 绘制存储占用环形图。
pub(super) fn donut_chart(analysis: &StorageAnalysis) -> CanvasView {
    let total = analysis.total_bytes.max(1);
    let segments: Vec<(u64, AdaptiveColor)> = analysis
        .categories
        .iter()
        .filter(|category| category.size_bytes > 0)
        .map(|category| (category.size_bytes, category_color(category.kind)))
        .collect();
    canvas(move || draw_donut(&segments, total))
        .size(px(DONUT_SIZE))
        .flex_shrink_0()
        .accessible(true)
        .label("存储占用分布环形图")
}

/// 环形图绘制：先画底轨，再按分类占比顺时针绘制弧段。
fn draw_donut(segments: &[(u64, AdaptiveColor)], total: u64) -> Painter {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let center = DONUT_SIZE / 2.0;
    let radius = (DONUT_SIZE - DONUT_STROKE) / 2.0;
    let mut painter = Painter::new()
        .line_width(DONUT_STROKE)
        .line_cap(LineCap::Butt)
        .stroke_style(nsh_core::element::color(TINT_14))
        .begin_path()
        .arc(center, center, radius, 0.0, TAU)
        .stroke();
    let mut start = -FRAC_PI_2;
    for (bytes, color) in segments {
        let sweep = (*bytes as f32 / total as f32) * TAU;
        if sweep <= f32::EPSILON {
            continue;
        }
        let end = start + sweep;
        painter = painter
            .stroke_style(nsh_core::element::color(*color))
            .begin_path()
            .arc(center, center, radius, start, end)
            .stroke();
        start = end;
    }
    painter
}

/// 两列图例，展示每个分类的颜色、占用与占比。
pub(super) fn legend_grid(analysis: &StorageAnalysis) -> View {
    let mut rows: Vec<View> = Vec::new();
    for pair in analysis.categories.chunks(2) {
        let mut row = view()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.0))
            .w_full();
        for category in pair {
            row = row.child(legend_item(category, analysis.total_bytes));
        }
        if pair.len() == 1 {
            row = row.child(view().flex_1().min_w(px(0.0)));
        }
        rows.push(row);
    }
    view()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .flex_1()
        .min_w(px(0.0))
        .children(rows)
}

/// 单个图例项。
fn legend_item(category: &StorageCategory, total: u64) -> View {
    view()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.0))
        .flex_1()
        .min_w(px(0.0))
        .child(
            view()
                .size(px(8.0))
                .flex_shrink_0()
                .mt(px(4.0))
                .rounded_full()
                .bg(category_color(category.kind)),
        )
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    t_body(category_label(category.kind), 11.5)
                        .text_color(TEXT_SOFT)
                        .font_weight(FontWeight::MEDIUM)
                        .number_of_lines(1u32)
                        .truncate(),
                )
                .child(
                    t_dim(
                        format!(
                            "{} · {}",
                            format_bytes(category.size_bytes),
                            format_share(category.size_bytes, total)
                        ),
                        10.5,
                    )
                    .number_of_lines(1u32)
                    .truncate(),
                ),
        )
}
