//! 主界面外壳：左侧独立悬浮导航面板 + 画布式内容区，不再用大面板包裹整页。

use super::icons::{icon, Icon};
use super::panel_surface::{panel_look, with_panel_surface};
use super::state::{Page, UiCtx};
use super::theme::*;
use super::{clients, home, settings, updates};
use nsh_core::prelude::*;

/// 外壳四周留白。
pub(crate) const SHELL_PADDING: f32 = 14.0;
/// 左侧导航面板宽度。
pub(crate) const SIDEBAR_WIDTH: f32 = 76.0;
/// 导航面板与内容区间距。
pub(crate) const CONTENT_GAP: f32 = 10.0;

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
/// 启动入场：左侧导航轴淡入，淡入完成后右侧主面板裁剪边从左向右卷轴展开。
pub(crate) fn shell_parts(ctx: &UiCtx, tour_mode: bool) -> (View, View) {
    let side_alpha = ctx.boot_side_alpha;
    let main_x = ctx.boot_main;
    let ctx_main_clip = ctx.clone();
    let unroll = paced(spring_unroll());
    let sidebar = sidebar(ctx, tour_mode).bind_opacity(&side_alpha);
    let content = view()
        .flex()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .clip_path(move || ctx_main_clip.boot_main_clip.get())
        .transition_clip_path()
        .ease_spring(unroll)
        .child(content(ctx, !tour_mode).bind_translate_x(&main_x));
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
            .border_1()
            .border_color(BORDER)
            .rounded_3xl()
            .py(px(14.0))
            .px(px(8.0))
            .gap(px(8.0))
            .shadow_lg()
            .window_drag(true),
        panel_look(ctx),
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
        .flex()
        .items_center()
        .justify_center()
        .size(px(48.0))
        .flex_shrink_0()
        .rounded_2xl()
        .bg(if active {
            ACCENT
        } else if tour_mode {
            PANEL_ALT
        } else {
            TRANSPARENT
        })
        .border_1()
        .border_color(if tour_mode && active {
            CYAN
        } else {
            TRANSPARENT
        })
        .role(AccessibilityRole::Button)
        .label(label)
        .window_drag(false)
        .on_press(move || {
            if !tour_mode {
                on_press();
            }
        })
        .hover(|s| {
            if active {
                s.bg(ACCENT_HOVER)
            } else {
                s.bg(PANEL_ALT)
            }
        })
        .active(|s| s.scale(0.96))
        .transition()
        .duration(MOTION_FAST)
        .ease_out()
        .child(icon(kind, 20.0, if active { INK } else { TEXT_SOFT }))
        .tooltip(
            view()
                .px(px(9.0))
                .py(px(5.0))
                .rounded_lg()
                .bg(POPUP)
                .border_1()
                .border_color(BORDER_STRONG)
                .child(
                    text(label)
                        .font_family(FONT_BODY)
                        .text_size(px(11.5))
                        .text_color(TEXT),
                )
                .into_element(),
        )
}

fn content(ctx: &UiCtx, animated: bool) -> View {
    let ctx_page = ctx.clone();
    let page_dynamic = dynamic(move || -> Vec<AnyElement> {
        let page = ctx_page.page.get();
        let view = match page {
            Page::Home => home::home_page(&ctx_page),
            Page::Clients => clients::clients_page(&ctx_page),
            Page::Updates => updates::updates_page(&ctx_page),
            Page::Settings => settings::settings_page(&ctx_page),
        };
        vec![view.into_element()]
    });
    let body = view()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .child(page_dynamic);
    let page_area = if animated {
        // 页面切换仅用纯平移弹簧，避免大容器透明度导致整页重绘。
        body.bind_translate_y(&ctx.page_slide)
    } else {
        body
    };
    with_panel_surface(
        view()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_hidden()
            .rounded_3xl(),
        panel_look(ctx),
    )
    .border_1()
    .border_color(BORDER)
    .child(page_area)
}
