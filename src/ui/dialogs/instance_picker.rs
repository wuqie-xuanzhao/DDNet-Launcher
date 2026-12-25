//! 主页实例选择器弹窗：搜索并切换默认客户端实例。

use super::dialog_panel;
use crate::models::{ClientHealth, ClientInstallation};
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::client_icon::client_icon;
use crate::ui::icons::{icon, Icon};
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

/// 选择主页实例弹窗。
pub(super) fn instance_picker_dialog(ctx: &UiCtx) -> View {
    let ctx_close = ctx.clone();
    let ctx_escape = ctx.clone();
    let ctx_list = ctx.clone();
    on_key_with(
        "escape",
        KeyOptions {
            when: When::Always,
            ..Default::default()
        },
        move |_| ctx_escape.close_instance_picker(),
    );
    dialog_panel(560.0)
        .p(px(24.0))
        .gap(px(14.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .child(t_title("选择主页实例", 24.0))
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(36.0))
                        .rounded_full()
                        .bg(TINT_06)
                        .border(px(BORDER_WIDTH))
                        .border_color(BORDER)
                        .role(AccessibilityRole::Button)
                        .label("关闭")
                        .window_drag(false)
                        .on_press(move || ctx_close.close_instance_picker())
                        .hover(|s| s.bg(PANEL_HOVER).border_color(BORDER_STRONG))
                        .active(|s| s.scale(0.94))
                        .transition()
                        .duration(MOTION_FAST)
                        .ease_out()
                        .child(icon(Icon::Close, 14.0, TEXT_SOFT)),
                ),
        )
        .child(view().w_full().h(px(1.0)).bg(BORDER))
        .child(search_field(ctx))
        .child(
            scroll()
                .scrollbar(false)
                .max_h(px(360.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    instance_rows(&ctx_list)
                })),
        )
}

fn search_field(ctx: &UiCtx) -> View {
    let ctx_input = ctx.clone();
    let field = text_input(
        ctx.instance_picker_query,
        "搜索实例",
        move |value: String| ctx_input.instance_picker_query.set(value),
    )
    .auto_focus(true)
    .flex_1()
    .min_w(px(0.0))
    .h(px(42.0))
    .px(px(0.0))
    .bg(TRANSPARENT)
    .border(px(0.0))
    .border_color(TRANSPARENT);
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .h(px(46.0))
        .px(px(14.0))
        .rounded_xl()
        .bg(INPUT_BG)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .child(icon(Icon::Search, 16.0, MUTED))
        .child(field)
}

fn instance_rows(ctx: &UiCtx) -> Vec<AnyElement> {
    let snapshot = ctx.snapshot.get();
    let query = ctx.instance_picker_query.get().trim().to_lowercase();
    if snapshot.clients.is_empty() {
        return vec![empty_hint("还没有登记客户端实例，请先到客户端管理添加。").into_element()];
    }
    let clients: Vec<&ClientInstallation> = snapshot
        .clients
        .iter()
        .filter(|client| matches_query(client, &query))
        .collect();
    if clients.is_empty() {
        return vec![empty_hint("没有匹配的实例。").into_element()];
    }
    vec![view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .children(clients.into_iter().map(|client| instance_row(ctx, client)))
        .into_element()]
}

fn empty_hint(message: &'static str) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .py(px(28.0))
        .child(t_dim(message, 12.0))
}

fn matches_query(client: &ClientInstallation, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let mut haystack = String::new();
    haystack.push_str(&client.display_name);
    haystack.push(' ');
    haystack.push_str(&client.client_id);
    haystack.push(' ');
    haystack.push_str(client.version.as_deref().unwrap_or_default());
    haystack.push(' ');
    haystack.push_str(&client.install_dir);
    haystack.to_lowercase().contains(query)
}

fn instance_subtitle(
    client: &ClientInstallation,
    healthy: bool,
    selectable: bool,
    is_current: bool,
) -> String {
    let version = client
        .version
        .as_deref()
        .filter(|version| !version.is_empty())
        .unwrap_or("版本未知");
    if !healthy {
        "目录不完整，请先在客户端管理重新校验。".to_string()
    } else if !selectable {
        "兼容性受限，暂不可设为默认实例。".to_string()
    } else if is_current {
        format!("{} · 版本 {} · 当前主页实例", client.client_id, version)
    } else {
        format!("{} · 版本 {}", client.client_id, version)
    }
}

fn instance_indicator(is_current: bool) -> AnyElement {
    if is_current {
        icon(Icon::Check, 18.0, ACCENT).into_element()
    } else {
        view().size(px(18.0)).into_element()
    }
}

fn instance_row(ctx: &UiCtx, client: &ClientInstallation) -> View {
    let healthy = client.health == ClientHealth::Ok;
    let selectable = healthy && client.compatibility.can_launch;
    let is_current = client.is_default;
    let title = instance_title(client);
    let subtitle = instance_subtitle(client, healthy, selectable, is_current);
    let row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .w_full()
        .p(px(14.0))
        .rounded_2xl()
        .bg(if is_current { ACCENT_TINT } else { TINT_06 })
        .border(px(BORDER_WIDTH))
        .border_color(if is_current { ACCENT_LINE } else { BORDER })
        .opacity(if selectable || is_current { 1.0 } else { 0.55 })
        .window_drag(false)
        .child(client_icon(34.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    t_title(title.clone(), 15.0)
                        .number_of_lines(1u32)
                        .truncate(),
                )
                .child(t_dim(subtitle, 11.5).number_of_lines(1u32).truncate()),
        )
        .child(instance_indicator(is_current));
    if is_current {
        let ctx_close = ctx.clone();
        row.role(AccessibilityRole::Button)
            .label(format!("关闭选择器，当前主页实例 {title}"))
            .on_press(move || ctx_close.close_instance_picker())
            .hover(|s| s.bg(PANEL_HOVER))
            .active(|s| s.scale(0.995))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
    } else if selectable {
        let ctx_select = ctx.clone();
        let client_id = client.id.clone();
        row.role(AccessibilityRole::Button)
            .label(format!("设为主页实例：{title}"))
            .on_press(move || {
                ctx_select.close_instance_picker();
                ctx_select.request(BackendRequest::SetDefaultClient {
                    id: client_id.clone(),
                });
            })
            .hover(|s| s.bg(PANEL_HOVER).border_color(BORDER_STRONG))
            .active(|s| s.scale(0.995))
            .transition()
            .duration(MOTION_FAST)
            .ease_out()
    } else {
        row.role(AccessibilityRole::Button)
            .label(format!("{title} 暂不可设为默认实例"))
            .disabled(true)
    }
}

fn instance_title(client: &ClientInstallation) -> String {
    match client
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty() && *version != client.display_name)
    {
        Some(version) => format!("{} {version}", client.display_name),
        None => client.display_name.clone(),
    }
}
