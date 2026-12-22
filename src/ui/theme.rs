//! 暗黑工作台主题：中性近黑底、近白主按钮与克制的青色状态强调。

use super::icons::{icon, Icon};
use nsh_core::element::input;
use nsh_core::prelude::*;

/// 动效规范：悬停/按压反馈时长（毫秒）。
pub(crate) const MOTION_FAST: f32 = 140.0;
/// 动效规范：开关、分段滑块等状态切换时长（毫秒）。
pub(crate) const MOTION_BASE: f32 = 200.0;
/// 动效规范：页面与引导步骤切换时长（毫秒）。
pub(crate) const MOTION_PAGE: f32 = 240.0;
/// 动效规范：弹窗与提示条入场时长（毫秒）。
pub(crate) const MOTION_OVERLAY: f32 = 180.0;
/// 动效规范：页面进入时的纵向位移（点）。
pub(crate) const MOTION_SLIDE: f32 = 10.0;

/// 应用主背景（窗口画布）。
pub(crate) const BG: Rgba = rgb(0x0f1012);
/// 更深一层的背景（输入框、进度槽、分段轨道）。
pub(crate) const BG_DEEP: Rgba = rgb(0x0b0c0e);
/// 浮层容器背景（侧栏、内容面板）。
pub(crate) const SURFACE: Rgba = rgb(0x17181b);
/// 卡片背景。
pub(crate) const PANEL: Rgba = rgb(0x1d1f23);
/// 次级卡片/列表行背景。
pub(crate) const PANEL_ALT: Rgba = rgb(0x26282d);
/// 悬停背景。
pub(crate) const PANEL_HOVER: Rgba = rgb(0x30323a);
/// 弹窗与浮层底色。
pub(crate) const POPUP: Rgba = rgb(0x1f2126);
/// 主文字色。
pub(crate) const TEXT: Rgba = rgb(0xf4f4f6);
/// 次级文字色。
pub(crate) const TEXT_SOFT: Rgba = rgb(0xd2d3d8);
/// 弱化文字色。
pub(crate) const MUTED: Rgba = rgb(0x8c8e96);
/// 近白主强调色（主按钮、选中项）。
pub(crate) const ACCENT: Rgba = rgb(0xe9e9ec);
/// 主强调色悬停态。
pub(crate) const ACCENT_HOVER: Rgba = rgb(0xffffff);
/// 深色文字（放在近白按钮/选中项上）。
pub(crate) const INK: Rgba = rgb(0x17181b);
/// 青色强调（进度、开关、运行状态）。
pub(crate) const CYAN: Rgba = rgb(0x41f2ff);
/// 成功绿。
pub(crate) const GREEN: Rgba = rgb(0x6fe3a1);
/// 警告黄。
pub(crate) const YELLOW: Rgba = rgb(0xffcc66);
/// 错误红。
pub(crate) const RED: Rgba = rgb(0xff8a80);
/// 普通边框。
pub(crate) const BORDER: Rgba = rgba(0xffffff14);
/// 强边框。
pub(crate) const BORDER_STRONG: Rgba = rgba(0xffffff2b);
/// 青色淡背景。
pub(crate) const CYAN_TINT: Rgba = rgba(0x41f2ff1a);
/// 青色边框。
pub(crate) const CYAN_LINE: Rgba = rgba(0x41f2ff66);
/// 成功淡背景。
pub(crate) const GREEN_TINT: Rgba = rgba(0x6fe3a11a);
/// 警告淡背景。
pub(crate) const YELLOW_TINT: Rgba = rgba(0xffcc661a);
/// 错误淡背景。
pub(crate) const RED_TINT: Rgba = rgba(0xff8a801f);
/// 遮罩层。
pub(crate) const OVERLAY: Rgba = rgba(0x040506c4);

/// 标题字体。
pub(crate) const FONT_DISPLAY: &str = "Bahnschrift";
/// 正文字体。
pub(crate) const FONT_BODY: &str = "Segoe UI";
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

/// 品牌图形标。
pub(crate) fn logo_mark(size: f32) -> View {
    let font = size * 0.36;
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.28))
        .bg(CYAN)
        .child(
            text("DD")
                .font_family(FONT_DISPLAY)
                .font_weight(FontWeight::BLACK)
                .text_size(px(font))
                .text_color(INK),
        )
}

/// 卡片容器。
pub(crate) fn panel() -> View {
    view()
        .flex()
        .flex_col()
        .bg(PANEL)
        .border_1()
        .border_color(BORDER)
        .rounded_2xl()
}

/// 近白实心胶囊主按钮。
pub(crate) fn btn_primary<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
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
        .window_drag(false)
        .on_press(on_press)
        .hover(|s| s.bg(ACCENT_HOVER))
        .active(|s| s.bg(rgb(0xd2d2d6)).scale(0.98))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 主按钮禁用/加载态。
pub(crate) fn btn_primary_disabled<L: IntoElement>(label: L) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(22.0))
        .rounded_full()
        .bg(rgba(0xe9e9ec33))
        .text_color(MUTED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .window_drag(false)
        .child(label)
}

/// 深色描边胶囊次按钮。
pub(crate) fn btn_secondary<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(PANEL_ALT)
        .border_1()
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .window_drag(false)
        .on_press(on_press)
        .hover(|s| s.bg(PANEL_HOVER))
        .active(|s| s.bg(rgb(0x22242a)).scale(0.98))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 次按钮禁用/加载态。
pub(crate) fn btn_secondary_disabled<L: IntoElement>(label: L) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(BG_DEEP)
        .border_1()
        .border_color(BORDER)
        .text_color(MUTED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .window_drag(false)
        .child(label)
}

/// 危险操作按钮（红色描边）。
pub(crate) fn btn_danger<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(42.0))
        .px(px(20.0))
        .rounded_full()
        .bg(RED_TINT)
        .border_1()
        .border_color(rgba(0xff8a8066))
        .text_color(RED)
        .text_size(px(13.5))
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .window_drag(false)
        .on_press(on_press)
        .hover(|s| s.bg(rgba(0xff8a8033)))
        .active(|s| s.scale(0.98))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 弱化文字按钮。
pub(crate) fn btn_quiet<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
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
        .window_drag(false)
        .on_press(on_press)
        .hover(|s| s.bg(rgba(0xffffff0d)).text_color(TEXT))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(label)
}

/// 小标签/徽章。
pub(crate) fn badge(label: impl IntoReactive<SharedString>, fg: Rgba, bg: Rgba) -> View {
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

/// 分段轨道控制：等宽选项 + 近白滑块指示器，切换时平滑滑动。
pub(crate) fn segmented_control(width: f32, items: Vec<SegmentedItem>) -> View {
    let count = items.len().max(1);
    let active_index = items.iter().position(|item| item.1).unwrap_or(0);
    let inner_width = (width - 8.0).max(1.0);
    let item_width = inner_width / count as f32;
    let mut buttons: Vec<View> = Vec::new();
    for (label, active, on_press) in items {
        buttons.push(
            view()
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
                .window_drag(false)
                .on_press(on_press)
                .hover(|s| if active { s } else { s.bg(rgba(0xffffff0a)) })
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
        .border_1()
        .border_color(BORDER)
        .window_drag(false)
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
        .bg(rgba(0xffffff0f))
        .border_1()
        .border_color(BORDER)
        .child(icon(kind, size * 0.5, TEXT))
}

/// 开关控件。
pub(crate) fn toggle_switch(checked: bool, on_toggle: impl Fn() + 'static) -> View {
    view()
        .flex()
        .items_center()
        .w(px(40.0))
        .h(px(23.0))
        .flex_shrink_0()
        .rounded_full()
        .border_1()
        .border_color(if checked { CYAN_LINE } else { BORDER_STRONG })
        .bg(if checked { CYAN_TINT } else { BG_DEEP })
        .window_drag(false)
        .on_press(on_toggle)
        .transition_colors()
        .duration(MOTION_BASE)
        .ease_out()
        .child(
            view()
                .size(px(15.0))
                .rounded_full()
                .ml(px(3.0))
                .bg(if checked { CYAN } else { MUTED })
                .translate_x(px(if checked { 18.0 } else { 0.0 }))
                .transition_transform()
                .duration(MOTION_BASE)
                .ease_out(),
        )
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
        .child(toggle_switch(checked, on_toggle))
}

/// 细进度条。
pub(crate) fn progress_bar(progress: impl Fn() -> f32 + 'static, fill: Rgba, height: f32) -> View {
    view()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(BG_DEEP)
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0xffffff0f))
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
        .bg(BG_DEEP)
        .border_1()
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(13.0))
        .font_family(FONT_BODY)
        .window_drag(false)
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
        .bg(BG_DEEP)
        .border_1()
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(12.0))
        .font_family(FONT_MONO)
        .window_drag(false)
        .on_change(move |text: &str| on_change(text.to_string()))
}

/// 内容面板上的静态星点装饰，不拦截指针事件。
pub(crate) fn ambient_dots() -> View {
    const DOTS: [(f32, f32, f32, u32); 14] = [
        (0.11, 0.16, 3.0, 0x24),
        (0.28, 0.09, 2.0, 0x1c),
        (0.47, 0.2, 2.0, 0x1a),
        (0.67, 0.1, 3.0, 0x22),
        (0.86, 0.17, 2.0, 0x1c),
        (0.93, 0.36, 3.0, 0x20),
        (0.16, 0.45, 2.0, 0x18),
        (0.39, 0.58, 2.0, 0x18),
        (0.58, 0.42, 3.0, 0x20),
        (0.78, 0.56, 2.0, 0x1a),
        (0.08, 0.76, 3.0, 0x22),
        (0.31, 0.85, 2.0, 0x1a),
        (0.61, 0.8, 3.0, 0x22),
        (0.9, 0.84, 2.0, 0x1c),
    ];
    let mut dots = Vec::new();
    for (x, y, size, alpha) in DOTS {
        dots.push(
            view()
                .absolute()
                .left(relative(x))
                .top(relative(y))
                .size(px(size))
                .rounded_full()
                .bg(rgba(0xffffff00 | alpha))
                .into_element(),
        );
    }
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .pointer_events(PointerEvents::None)
        .children(dots)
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
