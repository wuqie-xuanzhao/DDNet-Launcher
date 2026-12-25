//! 浅深色工作台主题：中性表面、高对比主强调色与自适应边框。

use super::icons::{icon, Icon};
use nsh_base::button;
pub(crate) use nsh_base::ButtonElement;
use nsh_core::element::input;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

mod palette;

pub(crate) use palette::*;

/// 动效规范：悬停/按压反馈时长（毫秒）。
pub(crate) const MOTION_FAST: f32 = 140.0;
/// 动效规范：开关、分段滑块等状态切换时长（毫秒）。
pub(crate) const MOTION_BASE: f32 = 200.0;
/// 关闭窗口、最小化、隐藏到托盘以及恢复展开的时长（毫秒）。
pub(crate) const MOTION_EXIT: f32 = 200.0;
/// 打断收起/恢复动画时按剩余距离缩放后的最短时长（毫秒）。
pub(crate) const MOTION_EXIT_MIN: f32 = 60.0;
/// 左侧栏切换主页面时交叉淡入淡出的时长（毫秒）。
pub(crate) const MOTION_PAGE: f32 = 160.0;
/// 窗口收起/恢复共用的 cubic-bezier(0.16, 1, 0.3, 1) 缓动：先快后慢。
pub(crate) const MOTION_WINDOW_EASE: Easing = Easing::Bezier(0.16, 1.0, 0.3, 1.0);
/// 窗口收起/恢复共用的 cubic-bezier(0.25, 0.46, 0.45, 0.94) 缓动：先快后慢，无回弹。
pub(crate) const MOTION_WINDOW_EASE: Easing = Easing::Bezier(0.25, 0.46, 0.45, 0.94);

/// 是否允许播放窗口收起动画；系统开启“减少动态效果”时直接落到终态。
pub(crate) fn motion_enabled() -> bool {
    !reduce_motion()
}
/// 卡片、输入框与按钮等标准边框粗细（逻辑点）。
pub(crate) const BORDER_WIDTH: f32 = 1.5;
/// 开关边框粗细（逻辑点），比普通描边更醒目。
pub(crate) const TOGGLE_BORDER_WIDTH: f32 = 2.0;
/// 键盘焦点环宽度（逻辑点）。
pub(crate) const FOCUS_RING_WIDTH: f32 = 2.0;

/// 标题字体。
pub(crate) const FONT_DISPLAY: &str = "MiSans";
/// 正文字体。
pub(crate) const FONT_BODY: &str = "MiSans";
/// 等宽字体。
pub(crate) const FONT_MONO: &str = "Cascadia Mono";

/// 标题文字。
pub(crate) fn t_title(content: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(content)
        .font_family(FONT_DISPLAY)
        .font_weight(FontWeight::BOLD)
        .text_size(px(size))
        .text_color(TEXT)
}

/// 小标题文字。
pub(crate) fn t_section(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .font_family(FONT_DISPLAY)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.0))
        .text_color(TEXT)
}

/// 正文文字。
pub(crate) fn t_body(content: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(content)
        .font_family(FONT_BODY)
        .text_size(px(size))
        .text_color(TEXT_SOFT)
}

/// 弱化说明文字。
pub(crate) fn t_dim(content: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(content)
        .font_family(FONT_BODY)
        .text_size(px(size))
        .text_color(MUTED)
}

/// 等宽文字（版本号、路径）。
pub(crate) fn t_mono(content: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(content)
        .font_family(FONT_MONO)
        .text_size(px(size))
        .text_color(TEXT_SOFT)
}

/// 品牌图形标：白色圆角底 + 深色小猫（assets/icon.svg）。
pub(crate) fn brand_mark(size: f32) -> Svg {
    svg(ImageSrc::svg_markup(include_str!("../../assets/icon.svg")))
        .w(px(size))
        .h(px(size))
}

/// 品牌图形标容器。
pub(crate) fn logo_mark(size: f32) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .child(brand_mark(size))
}
/// 卡片容器。
pub(crate) fn panel() -> View {
    view()
        .flex()
        .flex_col()
        .bg(PANEL)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .rounded_2xl()
}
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

/// 小标签/徽章。
pub(crate) fn badge(
    label: impl IntoReactive<SharedString>,
    fg: AdaptiveColor,
    bg: AdaptiveColor,
) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .h(px(22.0))
        .px(px(9.0))
        .rounded_full()
        .bg(bg)
        .child(
            text(label)
                .font_family(FONT_BODY)
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg),
        )
}

/// 分段控制项：标签、是否选中、点击回调。
pub(crate) type SegmentedItem = (&'static str, bool, Box<dyn Fn()>);

/// 分段轨道控制：等宽选项 + 主强调滑块指示器，切换时平滑滑动。
pub(crate) fn segmented_control(width: f32, items: Vec<SegmentedItem>) -> View {
    let count = items.len().max(1);
    let active_index = items.iter().position(|item| item.1).unwrap_or(0);
    let inner_width = (width - 8.0).max(1.0);
    let item_width = inner_width / count as f32;
    let mut buttons: Vec<ButtonElement> = Vec::new();
    for (label, active, on_press) in items {
        buttons.push(
            button()
                .selected(active)
                .accessibility_label(label)
                .on_press(on_press)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .h_full()
                .rounded_full()
                .text_color(if active { INK } else { TEXT_SOFT })
                .text_size(px(12.5))
                .font_family(FONT_BODY)
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .hover(|s| if active { s } else { s.bg(TINT_0A) })
                .focus_visible(|s| {
                    s.outline(px(FOCUS_RING_WIDTH))
                        .outline_color(ACCENT)
                        .outline_offset(px(2.0))
                })
                .transition_colors()
                .duration(MOTION_BASE)
                .ease_out()
                .child(text(label)),
        );
    }
    view()
        .relative()
        .w(px(width))
        .h(px(42.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(BG_DEEP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .child(
            view()
                .absolute()
                .top(px(3.0))
                .left(px(3.0))
                .w(px(item_width))
                .h(px(34.0))
                .rounded_full()
                .bg(ACCENT)
                .translate_x(px(active_index as f32 * item_width))
                .transition_transform()
                .duration(MOTION_BASE)
                .ease_out(),
        )
        .child(
            view()
                .relative()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .h_full()
                .px(px(3.0))
                .children(buttons),
        )
}

/// 图标底座（中性浅色方块）。
pub(crate) fn icon_tile(kind: Icon, size: f32) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.3))
        .bg(TINT_0A)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .child(icon(kind, size * 0.5, TEXT))
}

/// 开关控件；使用语义 Switch 并暴露可访问名称。
pub(crate) fn toggle_switch(
    checked: bool,
    accessibility_label: &'static str,
    on_toggle: impl Fn() + 'static,
) -> AnyElement {
    nsh_base::switch()
        .checked(checked)
        .accessibility_label(accessibility_label)
        .on_change(move |_next: &bool| on_toggle())
        .flex_shrink_0()
        .rounded_full()
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .track_style(move |s| {
            s.flex()
                .items_center()
                .w(px(40.0))
                .h(px(23.0))
                .rounded_full()
                .border(px(TOGGLE_BORDER_WIDTH))
                .border_color(if checked { ACCENT_LINE } else { BORDER_STRONG })
                .bg(if checked { ACCENT_TINT } else { BG_DEEP })
                .transition_colors()
                .duration(MOTION_BASE)
                .ease_out()
        })
        .thumb_style(move |s| {
            s.size(px(15.0))
                .rounded_full()
                .ml(px(3.0))
                .bg(if checked { ACCENT } else { MUTED })
                .translate_x(px(if checked { 18.0 } else { 0.0 }))
                .transition_transform()
                .duration(MOTION_BASE)
                .ease_out()
        })
        .into_element()
}

/// 带标题与说明的开关行。
pub(crate) fn toggle_row(
    title: &'static str,
    description: &'static str,
    checked: bool,
    on_toggle: impl Fn() + 'static,
) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap_4()
        .py_3()
        .child(
            view()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .child(t_body(title, 13.0).text_color(TEXT))
                .child(t_dim(description, 11.5)),
        )
        .child(toggle_switch(checked, title, on_toggle))
}

/// 细进度条。
pub(crate) fn progress_bar(
    progress: impl Fn() -> f32 + 'static,
    fill: AdaptiveColor,
    height: f32,
) -> View {
    view()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(BG_DEEP)
        .overflow_hidden()
        .border(px(BORDER_WIDTH))
        .border_color(TINT_0A)
        .child(
            view()
                .h_full()
                .rounded_full()
                .bg(fill)
                .w(move || Length::from(relative(progress().clamp(0.0, 1.0)))),
        )
}

/// 文本输入框（单行）。
pub(crate) fn text_input(
    value: impl IntoReactive<String>,
    placeholder: &'static str,
    on_change: impl Fn(String) + 'static,
) -> Input {
    input()
        .value(value)
        .placeholder(placeholder)
        .h(px(42.0))
        .px_3()
        .rounded_xl()
        .bg(INPUT_BG)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(13.0))
        .font_family(FONT_BODY)
        .on_change(move |text: &str| on_change(text.to_string()))
}

/// 多行文本输入框。
pub(crate) fn text_area(
    value: impl IntoReactive<String>,
    placeholder: &'static str,
    height: f32,
    on_change: impl Fn(String) + 'static,
) -> Input {
    input()
        .multiline(true)
        .value(value)
        .placeholder(placeholder)
        .h(px(height))
        .p(px(10.0))
        .rounded_xl()
        .bg(INPUT_BG)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(12.0))
        .font_family(FONT_MONO)
        .on_change(move |text: &str| on_change(text.to_string()))
}

/// 人类可读的字节数。
pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut index = 0;
    while value >= 1024.0 && index < UNITS.len() - 1 {
        value /= 1024.0;
        index += 1;
    }
    if index == 0 {
        format!("{} {}", bytes, UNITS[index])
    } else {
        format!("{:.1} {}", value, UNITS[index])
    }
}

/// 百分比文案。
pub(crate) fn format_percent(fraction: f32) -> String {
    format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0)
}

/// 客户端健康状态徽章。
pub(crate) fn health_badge(health: &crate::models::ClientHealth) -> View {
    use crate::models::ClientHealth;
    match health {
        ClientHealth::Ok => badge("结构完整", GREEN, GREEN_TINT),
        ClientHealth::MissingExecutable => badge("缺少可执行文件", RED, RED_TINT),
        ClientHealth::MissingStorageCfg => badge("缺少 storage.cfg", RED, RED_TINT),
        ClientHealth::MissingDataDir => badge("缺少 data 目录", RED, RED_TINT),
    }
}

/// 安装历史状态徽章。
pub(crate) fn history_status_badge(status: &crate::models::InstallHistoryStatus) -> View {
    use crate::models::InstallHistoryStatus;
    match status {
        InstallHistoryStatus::Completed => badge("已完成", GREEN, GREEN_TINT),
        InstallHistoryStatus::Failed => badge("失败", RED, RED_TINT),
        InstallHistoryStatus::RolledBack => badge("已回滚", YELLOW, YELLOW_TINT),
    }
}

/// 通用悬浮提示气泡；使用语义 Tooltip，支持键盘焦点与 Esc 收起。
pub(crate) fn tooltip_box(label: impl IntoReactive<SharedString>) -> nsh_base::TooltipElement {
    nsh_base::tooltip().delay(450.0).child(
        view()
            .px(px(9.0))
            .py(px(5.0))
            .rounded_lg()
            .bg(POPUP)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER_STRONG)
            .pointer_events(PointerEvents::None)
            .child(
                text(label)
                    .font_family(FONT_BODY)
                    .text_size(px(11.5))
                    .text_color(TEXT),
            ),
    )
}
