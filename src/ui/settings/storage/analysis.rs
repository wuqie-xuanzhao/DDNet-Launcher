//! 设置页存储分析面板：总览环形图、分类明细与统计说明。

mod chart;

use crate::service::{
    StorageAnalysis, StorageCategory, StorageCategoryKind, StorageItem, StorageOverview,
};
use crate::ui::icons::{icon, Icon};
use crate::ui::settings::t_group;
use crate::ui::state::{StorageBusy, UiCtx};
use crate::ui::theme::*;
use chart::{donut_chart, legend_grid, total_column};
use nsh_base::button;
use nsh_core::prelude::*;
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

/// 占用数值列宽度（逻辑点）。
const SIZE_COLUMN_WIDTH: f32 = 108.0;

/// 渲染存储分析区域：标题、摘要卡片、分类列表与统计说明。
pub(super) fn storage_analysis_panel(
    ctx: &UiCtx,
    overview: &StorageOverview,
    busy: Option<StorageBusy>,
) -> View {
    let analysis = &overview.analysis;
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(t_group("存储分析"))
        .child(summary_card(ctx, analysis, busy))
        .child(category_list(ctx, analysis, busy))
        .child(notes_disclosure(ctx))
}

/// 总占用、环形图、图例与操作按钮组成的摘要卡片。
fn summary_card(ctx: &UiCtx, analysis: &StorageAnalysis, busy: Option<StorageBusy>) -> View {
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(18.0))
        .child(summary_header(ctx, analysis, busy))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(20.0))
                .w_full()
                .child(total_column(analysis.total_bytes))
                .child(donut_chart(analysis))
                .child(legend_grid(analysis)),
        )
}

/// 摘要卡片顶部：统计时间与校验、刷新按钮。
fn summary_header(ctx: &UiCtx, analysis: &StorageAnalysis, busy: Option<StorageBusy>) -> View {
    let ctx_verify = ctx.clone();
    let verify_label = if busy == Some(StorageBusy::VerifyBackups) {
        "校验中…"
    } else {
        "校验备份"
    };
    let verify = if busy.is_some() {
        btn_compact_disabled(compact_label(Icon::Check, verify_label, false)).into_element()
    } else {
        btn_compact(compact_label(Icon::Check, verify_label, true), move || {
            ctx_verify.verify_backups()
        })
        .accessibility_label("校验全部备份是否可恢复")
        .into_element()
    };
    let ctx_refresh = ctx.clone();
    let refresh_label = if busy == Some(StorageBusy::Load) {
        "统计中…"
    } else {
        "刷新分析"
    };
    let refresh = if busy.is_some() {
        btn_compact_disabled(compact_label(Icon::Refresh, refresh_label, false)).into_element()
    } else {
        btn_compact(
            compact_label(Icon::Refresh, refresh_label, true),
            move || ctx_refresh.load_storage(),
        )
        .accessibility_label("重新统计存储占用")
        .into_element()
    };
    let time_text = format_analysis_time(&analysis.scanned_at);
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .child(
            t_dim(format!("更新于 {time_text}"), 11.0)
                .number_of_lines(1u32)
                .truncate(),
        )
        .child(view().flex_1().min_w(px(0.0)))
        .child(verify)
        .child(refresh)
}

/// 紧凑按钮中的图标与文字。
fn compact_label(kind: Icon, label: &'static str, enabled: bool) -> View {
    let color = if enabled { TEXT } else { MUTED };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(icon(kind, 14.0, color))
        .child(
            text(label)
                .font_family(FONT_BODY)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color),
        )
}

/// 分类列表卡片：表头、各分类行与展开的明细。
fn category_list(ctx: &UiCtx, analysis: &StorageAnalysis, busy: Option<StorageBusy>) -> View {
    let expanded = ctx.storage_analysis_expanded.get();
    let mut card = panel().w_full().overflow_hidden().child(list_header());
    for category in &analysis.categories {
        let is_open = expanded.contains(&category.kind);
        card = card
            .child(list_divider())
            .child(category_row(ctx, category, is_open, busy));
        if is_open && !category.items.is_empty() {
            card = card.child(category_items(category.kind, &category.items));
        }
    }
    card
}

/// 列表表头：左右两列分别对齐名称与占用。
fn list_header() -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .px(px(18.0))
        .py(px(12.0))
        .child(t_dim("数据类型", 11.0).font_weight(FontWeight::SEMIBOLD))
        .child(view().flex_1())
        .child(
            view().w(px(SIZE_COLUMN_WIDTH)).flex_shrink_0().child(
                t_dim("占用", 11.0)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_right(),
            ),
        )
}

/// 分类行间的细分隔线。
fn list_divider() -> View {
    view()
        .w_full()
        .px(px(18.0))
        .child(view().w_full().h(px(1.0)).bg(BORDER))
}

/// 单个分类行：展开按钮、可选清理动作与右侧占用。
fn category_row(
    ctx: &UiCtx,
    category: &StorageCategory,
    expanded: bool,
    busy: Option<StorageBusy>,
) -> View {
    let mut row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .child(category_toggle(ctx, category, expanded));
    if category.kind == StorageCategoryKind::Cache {
        row = row.child(cache_cleanup_button(ctx, busy));
    }
    row.child(
        view()
            .flex()
            .flex_row()
            .justify_end()
            .w(px(SIZE_COLUMN_WIDTH))
            .flex_shrink_0()
            .child(
                t_body(format_bytes(category.size_bytes), 13.0)
                    .text_color(TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_right(),
            ),
    )
}

/// 分类展开/收起按钮。
fn category_toggle(ctx: &UiCtx, category: &StorageCategory, expanded: bool) -> ButtonElement {
    let ctx_toggle = ctx.clone();
    let kind = category.kind;
    let has_items = !category.items.is_empty();
    let label = category_label(kind);
    let state_text = if !has_items {
        "无明细"
    } else if expanded {
        "收起明细"
    } else {
        "展开明细"
    };
    let chevron = if has_items {
        icon(
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            14.0,
            MUTED,
        )
        .into_element()
    } else {
        view().size(px(14.0)).flex_shrink_0().into_element()
    };
    let toggle = button()
        .disabled(!has_items)
        .selected(expanded)
        .accessibility_label(format!(
            "{label}：{}，{} 个文件，{state_text}",
            format_bytes(category.size_bytes),
            category.file_count
        ))
        .on_press(move || ctx_toggle.toggle_storage_analysis_category(kind))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .flex_1()
        .min_w(px(0.0))
        .h(px(38.0))
        .px(px(6.0))
        .rounded_xl()
        .bg(TRANSPARENT)
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition_colors()
        .duration(MOTION_FAST)
        .ease_out();
    let toggle = if has_items {
        toggle.hover(|s| s.bg(TINT_06)).active(|s| s.bg(TINT_12))
    } else {
        toggle
    };
    toggle
        .child(chevron)
        .child(icon(Icon::Folder, 16.0, category_color(kind)))
        .child(
            text(label)
                .font_family(FONT_BODY)
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if has_items { TEXT } else { TEXT_SOFT }),
        )
        .child(
            t_dim(format!("{} 个文件", category.file_count), 11.0)
                .number_of_lines(1u32)
                .truncate(),
        )
}

/// 缓存分类行内的过期缓存清理按钮。
fn cache_cleanup_button(ctx: &UiCtx, busy: Option<StorageBusy>) -> AnyElement {
    let ctx_clear = ctx.clone();
    let label = if busy == Some(StorageBusy::ClearCache) {
        "清理中…"
    } else {
        "清理过期缓存"
    };
    let content = compact_label(Icon::Trash, label, busy.is_none());
    let button = if busy.is_some() {
        btn_compact_disabled(content)
    } else {
        btn_compact(content, move || ctx_clear.clear_expired_cache())
    };
    button
        .accessibility_label("清理超过保留期的下载缓存")
        .into_element()
}

/// 展开的分类明细列表。
fn category_items(kind: StorageCategoryKind, items: &[StorageItem]) -> View {
    let rows: Vec<AnyElement> = items
        .iter()
        .map(|item| item_row(kind, item).into_element())
        .collect();
    view()
        .flex()
        .flex_col()
        .w_full()
        .pb(px(8.0))
        .bg(TINT_06)
        .children(rows)
}

/// 单个明细行：图标、名称与占用。
fn item_row(kind: StorageCategoryKind, item: &StorageItem) -> View {
    let icon_kind = if item.is_dir {
        Icon::Folder
    } else {
        Icon::File
    };
    let label = item_display_name(kind, &item.name);
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .w_full()
        .pl(px(50.0))
        .pr(px(18.0))
        .py(px(6.0))
        .child(icon(icon_kind, 14.0, MUTED))
        .child(
            t_body(label, 12.0)
                .text_color(TEXT_SOFT)
                .number_of_lines(1u32)
                .truncate()
                .flex_1()
                .min_w(px(0.0)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .justify_end()
                .w(px(SIZE_COLUMN_WIDTH))
                .flex_shrink_0()
                .child(t_dim(format_bytes(item.size_bytes), 11.5).text_right()),
        )
}

/// 统计说明折叠入口与展开后的说明内容。
fn notes_disclosure(ctx: &UiCtx) -> View {
    let open = ctx.storage_analysis_notes_open.get();
    let ctx_toggle = ctx.clone();
    let toggle = button()
        .selected(open)
        .accessibility_label(if open {
            "收起统计说明"
        } else {
            "展开统计说明"
        })
        .on_press(move || ctx_toggle.toggle_storage_analysis_notes())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(30.0))
        .px(px(4.0))
        .rounded_xl()
        .bg(TRANSPARENT)
        .hover(|s| s.bg(TINT_06))
        .active(|s| s.bg(TINT_12))
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition_colors()
        .duration(MOTION_FAST)
        .ease_out()
        .child(icon(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            12.0,
            MUTED,
        ))
        .child(t_dim("统计说明", 11.5).text_color(TEXT_SOFT));
    let mut container = view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .child(view().flex().flex_row().w_full().child(toggle));
    if open {
        container = container.child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .w_full()
                .p(px(14.0))
                .rounded_xl()
                .bg(TINT_06)
                .border(px(BORDER_WIDTH))
                .border_color(BORDER)
                .child(t_dim(
                    "统计范围：启动器数据目录、下载缓存与备份仓库中的有效备份；不扫描已登记的外部客户端目录。",
                    11.5,
                ))
                .child(t_dim(
                    "分类口径：受管客户端包含受管程序目录与版本实例；缓存包含下载、清单与解压暂存；其他为数据目录中未归类的文件。",
                    11.5,
                ))
                .child(t_dim(
                    "清理缓存只删除超过 30 天未使用的下载缓存，不影响正在进行的下载、安装任务或已有备份；目录遍历限制深度，无法读取的条目按 0 计入。",
                    11.5,
                )),
        );
    }
    container
}

/// 分类显示名称。
fn category_label(kind: StorageCategoryKind) -> &'static str {
    match kind {
        StorageCategoryKind::Cache => "缓存数据",
        StorageCategoryKind::ManagedClients => "受管客户端",
        StorageCategoryKind::ConfigProfiles => "配置方案",
        StorageCategoryKind::Database => "数据库",
        StorageCategoryKind::Backups => "数据库备份",
        StorageCategoryKind::LauncherState => "启动器配置",
        StorageCategoryKind::Other => "其他",
    }
}

/// 分类图表颜色。
fn category_color(kind: StorageCategoryKind) -> AdaptiveColor {
    match kind {
        StorageCategoryKind::Cache => DATA_CACHE,
        StorageCategoryKind::ManagedClients => DATA_CLIENTS,
        StorageCategoryKind::ConfigProfiles => DATA_CONFIG,
        StorageCategoryKind::Database => DATA_DATABASE,
        StorageCategoryKind::Backups => DATA_BACKUPS,
        StorageCategoryKind::LauncherState => DATA_STATE,
        StorageCategoryKind::Other => DATA_OTHER,
    }
}

/// 明细显示名称；对缓存固定子目录做中文映射。
fn item_display_name(kind: StorageCategoryKind, name: &str) -> String {
    if kind != StorageCategoryKind::Cache {
        return name.to_string();
    }
    match name {
        "downloads" => "安装包下载缓存".to_string(),
        "manifests" => "清单缓存".to_string(),
        "staging" => "解压暂存".to_string(),
        _ => name.to_string(),
    }
}

/// 占用占比文案（保留一位小数）。
fn format_share(size_bytes: u64, total_bytes: u64) -> String {
    if total_bytes == 0 {
        return "0.0%".to_string();
    }
    let share = size_bytes as f64 / total_bytes as f64 * 100.0;
    format!("{share:.1}%")
}

/// 把 UTC RFC3339 统计时间转成本地可读时间。
fn format_analysis_time(scanned_at: &str) -> String {
    let Ok(parsed) = OffsetDateTime::parse(scanned_at, &Rfc3339) else {
        return scanned_at.to_string();
    };
    let offset = UtcOffset::local_offset_at(parsed).unwrap_or(UtcOffset::UTC);
    let local = parsed.to_offset(offset);
    format!(
        "{}年{}月{}日 {:02}:{:02}",
        local.year(),
        u8::from(local.month()),
        local.day(),
        local.hour(),
        local.minute()
    )
}
