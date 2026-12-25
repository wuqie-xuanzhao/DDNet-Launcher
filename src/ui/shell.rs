//! 主界面外壳：左侧独立悬浮导航面板 + 画布式内容区，不再用大面板包裹整页。

use super::icons::{icon, Icon};
use super::panel_surface::with_panel_surface;
use super::state::{Page, UiCtx};
use super::theme::*;
use super::{accounts, clients, home, settings, updates};
use nsh_base::button;
use nsh_core::prelude::*;

/// 外壳四周留白。
pub(crate) const SHELL_PADDING: f32 = 14.0;
/// 左侧导航面板宽度。
pub(crate) const SIDEBAR_WIDTH: f32 = 76.0;
/// 导航面板与内容区间距。
pub(crate) const CONTENT_GAP: f32 = 10.0;
/// 主页面顶部留白（逻辑点）：避开右上角悬浮窗口控制胶囊，避免与页面操作按钮重叠。
pub(crate) const PAGE_TOP_PADDING: f32 = 48.0;

/// 主界面完整外壳。
pub(crate) fn shell_view(ctx: &UiCtx) -> View {
    let (sidebar, content) = shell_parts(ctx, false);
    view()
        .size_full()
        .flex()
        .flex_row()
        .overflow_hidden()
        .p(px(SHELL_PADDING))
        .gap(px(CONTENT_GAP))
        .child(sidebar)
        .child(content)
}

/// 拆分侧边导航面板与页面内容，供主界面与导览复用。
pub(crate) fn shell_parts(ctx: &UiCtx, tour_mode: bool) -> (View, View) {
    let sidebar = sidebar(ctx, tour_mode);
    let content = view()
        .flex()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .child(content(ctx));
    (sidebar, content)
}

fn sidebar(ctx: &UiCtx, tour_mode: bool) -> View {
    let ctx_nav = ctx.clone();
    let nav = dynamic(move || -> Vec<AnyElement> {
        let current = ctx_nav.page.get();
        vec![view()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .w_full()
            .child(nav_item(
                (Icon::Play, "启动台"),
                current == Page::Home,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Home)
                },
            ))
            .child(nav_item(
                (Icon::Grid, "客户端"),
                current == Page::Clients,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Clients)
                },
            ))
            .child(nav_item(
                (Icon::Sparkles, "配置"),
                current == Page::Accounts,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Accounts)
                },
            ))
            .child(nav_item(
                (Icon::Refresh, "更新"),
                current == Page::Updates,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.go_to_page(Page::Updates)
                },
            ))
            .into_element()]
    });
    let ctx_settings = ctx.clone();
    let settings_item = dynamic(move || -> Vec<AnyElement> {
        let ctx_click = ctx_settings.clone();
        vec![nav_item(
            (Icon::Settings, "设置"),
            ctx_settings.page.get() == Page::Settings,
            tour_mode,
            move || ctx_click.go_to_page(Page::Settings),
        )
        .into_element()]
    });
    with_panel_surface(
        view()
            .flex()
            .flex_col()
            .items_center()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_shrink_0()
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .rounded_3xl()
            .py(px(14.0))
            .px(px(8.0))
            .gap(px(8.0))
            .shadow_lg()
            .window_drag(true),
        ctx,
    )
    .child(logo_mark(38.0))
    .child(view().w(px(26.0)).h(px(1.0)).bg(BORDER).my(px(4.0)))
    .child(view().w_full().child(nav))
    .child(view().flex_1())
    .child(settings_item)
}

fn nav_item(
    meta: (Icon, &'static str),
    active: bool,
    tour_mode: bool,
    on_press: impl Fn() + 'static,
) -> View {
    let (kind, label) = meta;
    view()
        .size(px(48.0))
        .flex_shrink_0()
        .window_drag(false)
        .child(
            button()
                .selected(active)
                .accessibility_label(label)
                .on_press(move || {
                    if !tour_mode {
                        on_press();
                    }
                })
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded_2xl()
                .bg(if active {
                    ACCENT
                } else if tour_mode {
                    PANEL_ALT
                } else {
                    TRANSPARENT
                })
                .border(px(BORDER_WIDTH))
                .border_color(if tour_mode && active {
                    ACCENT
                } else {
                    TRANSPARENT
                })
                .hover(|s| {
                    if active {
                        s.bg(ACCENT_HOVER)
                    } else {
                        s.bg(PANEL_ALT)
                    }
                })
                .active(|s| s.scale(0.96))
                .focus_visible(|s| {
                    s.outline(px(FOCUS_RING_WIDTH))
                        .outline_color(ACCENT)
                        .outline_offset(px(2.0))
                })
                .transition()
                .duration(MOTION_FAST)
                .ease_out()
                .child(icon(kind, 20.0, if active { INK } else { TEXT_SOFT }))
                .tooltip(tooltip_box(label)),
        )
}

/// 渲染指定主页面内容。
fn page_view(ctx: &UiCtx, page: Page) -> View {
    match page {
        Page::Home => home::home_page(ctx),
        Page::Clients => clients::clients_page(ctx),
        Page::Accounts => accounts::accounts_page(ctx),
        Page::Updates => updates::updates_page(ctx),
        Page::Settings => settings::settings_page(ctx),
    }
}

fn content(ctx: &UiCtx) -> View {
    let ctx_page = ctx.clone();
    let fade = ctx.page_fade_progress;
    let page_body = dynamic(move || -> Vec<AnyElement> {
        let current = ctx_page.page.get();
        let previous = ctx_page.page_previous.get();
        let mut layers = Vec::with_capacity(3);
        if let Some(previous) = previous {
            let fade_out = fade;
            layers.push(
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .flex()
                    .flex_col()
                    .z_index(0)
                    .pointer_events(PointerEvents::None)
                    .opacity(move || (1.0 - fade_out.get()).clamp(0.0, 1.0))
                    .child(page_view(&ctx_page, previous))
                    .into_element(),
            );
            // 拦截层位于旧页之上、新页之下：空区点击不再落到旧页控件，新页自身控件仍可点击。
            layers.push(
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .z_index(1)
                    .pointer_events(PointerEvents::Auto)
                    .on_press(|| {})
                    .into_element(),
            );
        }
        let fade_in = fade;
        layers.push(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .flex()
                .flex_col()
                .z_index(2)
                .opacity(move || fade_in.get().clamp(0.0, 1.0))
                .child(page_view(&ctx_page, current))
                .into_element(),
        );
        layers
    });
    let body = view()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .relative()
        .child(page_body);
    with_panel_surface(
        view()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_hidden()
            .rounded_3xl(),
        ctx,
    )
    .border(px(BORDER_WIDTH))
    .border_color(BORDER)
    .child(body)
}
