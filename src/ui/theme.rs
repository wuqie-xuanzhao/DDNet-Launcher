//! 工业霓虹主题色、字体与通用控件。

use nsh_core::element::input;
use nsh_core::prelude::*;

/// 应用主背景。
pub(crate) const BG: Rgba = rgb(0x0a0e13);
/// 更深一层的背景（输入框、进度槽）。
pub(crate) const BG_DEEP: Rgba = rgb(0x070b10);
/// 卡片背景。
pub(crate) const PANEL: Rgba = rgb(0x111820);
/// 次级卡片/高亮卡片背景。
pub(crate) const PANEL_ALT: Rgba = rgb(0x17212b);
/// 悬停背景。
pub(crate) const PANEL_HOVER: Rgba = rgb(0x1e2c38);
/// 主文字色。
pub(crate) const TEXT: Rgba = rgb(0xeaf3f7);
/// 次级文字色。
pub(crate) const TEXT_SOFT: Rgba = rgb(0xb9c8d2);
/// 弱化文字色。
pub(crate) const MUTED: Rgba = rgb(0x758591);
/// 核心霓虹青。
pub(crate) const CYAN: Rgba = rgb(0x41f2ff);
/// 青色高亮。
pub(crate) const CYAN_BRIGHT: Rgba = rgb(0x86f8ff);
/// 深色文字（放在青色按钮上）。
pub(crate) const INK: Rgba = rgb(0x051419);
/// 成功绿。
pub(crate) const GREEN: Rgba = rgb(0x58e6aa);
/// 警告黄。
pub(crate) const YELLOW: Rgba = rgb(0xffc266);
/// 错误红。
pub(crate) const RED: Rgba = rgb(0xff6b7a);
/// 普通边框。
pub(crate) const BORDER: Rgba = rgba(0xffffff16);
/// 强边框。
pub(crate) const BORDER_STRONG: Rgba = rgba(0xffffff2e);
/// 青色淡背景。
pub(crate) const CYAN_TINT: Rgba = rgba(0x41f2ff1c);
/// 青色边框。
pub(crate) const CYAN_LINE: Rgba = rgba(0x41f2ff70);
/// 成功淡背景。
pub(crate) const GREEN_TINT: Rgba = rgba(0x58e6aa1a);
/// 警告淡背景。
pub(crate) const YELLOW_TINT: Rgba = rgba(0xffc2661c);
/// 错误淡背景。
pub(crate) const RED_TINT: Rgba = rgba(0xff6b7a1c);
/// 遮罩层。
pub(crate) const OVERLAY: Rgba = rgba(0x04070bcc);

/// 标题字体。
pub(crate) const FONT_DISPLAY: &str = "Bahnschrift";
/// 正文字体。
pub(crate) const FONT_BODY: &str = "Segoe UI";
/// 符号图标字体。
pub(crate) const FONT_ICON: &str = "Segoe UI Symbol";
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
        .text_size(px(15.0))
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
        .rounded(px(size * 0.26))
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

/// 主按钮（青色实心胶囊）。
pub(crate) fn btn_primary<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(38.0))
        .px_5()
        .rounded_full()
        .bg(CYAN)
        .border_1()
        .border_color(CYAN_BRIGHT)
        .text_color(INK)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .on_press(on_press)
        .hover(|s| s.bg(CYAN_BRIGHT))
        .active(|s| s.bg(rgb(0x2ecbd7)))
        .child(label)
}

/// 次按钮（描边胶囊）。
pub(crate) fn btn_secondary<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(38.0))
        .px_5()
        .rounded_full()
        .bg(PANEL_ALT)
        .border_1()
        .border_color(BORDER_STRONG)
        .text_color(TEXT)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .on_press(on_press)
        .hover(|s| s.bg(PANEL_HOVER))
        .active(|s| s.bg(rgb(0x111a22)))
        .child(label)
}

/// 危险操作按钮（红色描边）。
pub(crate) fn btn_danger<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(38.0))
        .px_5()
        .rounded_full()
        .bg(RED_TINT)
        .border_1()
        .border_color(rgba(0xff6b7a60))
        .text_color(RED)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .on_press(on_press)
        .hover(|s| s.bg(rgba(0xff6b7a2e)))
        .child(label)
}

/// 弱化文字按钮。
pub(crate) fn btn_quiet<L: IntoElement>(label: L, on_press: impl Fn() + 'static) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(34.0))
        .px_3()
        .rounded_full()
        .text_color(MUTED)
        .text_size(px(12.0))
        .on_press(on_press)
        .hover(|s| s.bg(rgba(0xffffff0d)).text_color(TEXT))
        .child(label)
}

/// 小标签/徽章。
pub(crate) fn badge(label: impl IntoReactive<SharedString>, fg: Rgba, bg: Rgba) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .h(px(21.0))
        .px_2()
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

/// 胶囊选项（分段开关/标签选择）。
pub(crate) fn segmented_option(
    label: impl IntoReactive<SharedString>,
    active: bool,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.0))
        .px_4()
        .rounded_full()
        .border_1()
        .border_color(if active { CYAN_LINE } else { BORDER })
        .bg(if active { CYAN_TINT } else { PANEL })
        .text_color(if active { CYAN } else { TEXT_SOFT })
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .on_press(on_press)
        .hover(|s| s.bg(PANEL_HOVER))
        .child(text(label))
}

/// 开关控件。
pub(crate) fn toggle_switch(checked: bool, on_toggle: impl Fn() + 'static) -> View {
    view()
        .flex()
        .items_center()
        .w(px(38.0))
        .h(px(22.0))
        .rounded_full()
        .border_1()
        .border_color(if checked { CYAN_LINE } else { BORDER_STRONG })
        .bg(if checked { CYAN_TINT } else { PANEL_ALT })
        .on_press(on_toggle)
        .child(
            view()
                .size(px(14.0))
                .rounded_full()
                .ml(px(if checked { 21.0 } else { 3.0 }))
                .bg(if checked { CYAN } else { MUTED }),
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

/// 水平分割线。
pub(crate) fn divider() -> View {
    view().w_full().h(px(1.0)).bg(BORDER)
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
        .h(px(38.0))
        .px_3()
        .rounded_lg()
        .bg(BG_DEEP)
        .border_1()
        .border_color(BORDER)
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
        .rounded_lg()
        .bg(BG_DEEP)
        .border_1()
        .border_color(BORDER)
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
