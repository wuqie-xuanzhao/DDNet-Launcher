//! 主界面外壳：左侧导航 + 页面内容。

use super::state::{Page, UiCtx};
use super::theme::*;
use super::{clients, home, settings, updates};
use nsh_core::prelude::*;

/// 侧边栏宽度。
pub(crate) const SIDEBAR_WIDTH: f32 = 220.0;

/// 主界面完整外壳。
pub(crate) fn shell_view(ctx: &UiCtx) -> View {
    let (sidebar, content) = shell_parts(ctx, false);
    view()
        .size_full()
        .flex()
        .flex_row()
        .bg(BG)
        .child(sidebar)
        .child(content)
}

/// 拆分侧边栏与页面内容，供主界面与导览复用。
pub(crate) fn shell_parts(ctx: &UiCtx, tour_mode: bool) -> (View, View) {
    (sidebar(ctx, tour_mode), content(ctx))
}

fn sidebar(ctx: &UiCtx, tour_mode: bool) -> View {
    let ctx_nav = ctx.clone();
    let nav = dynamic(move || -> Vec<AnyElement> {
        let current = ctx_nav.page.get();
        vec![
            nav_item("▶", "启动台", current == Page::Home, tour_mode, {
                let ctx = ctx_nav.clone();
                move || ctx.page.set(Page::Home)
            })
            .into_element(),
            nav_item(
                "▦",
                "客户端管理",
                current == Page::Clients,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.page.set(Page::Clients)
                },
            )
            .into_element(),
            nav_item(
                "↻",
                "更新与下载",
                current == Page::Updates,
                tour_mode,
                {
                    let ctx = ctx_nav.clone();
                    move || ctx.page.set(Page::Updates)
                },
            )
            .into_element(),
            nav_item("⚙", "设置", current == Page::Settings, tour_mode, {
                let ctx = ctx_nav.clone();
                move || ctx.page.set(Page::Settings)
            })
            .into_element(),
        ]
    });
    let ctx_profile = ctx.clone();
    view()
        .flex()
        .flex_col()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(0x0b1118))
        .border_r_1()
        .border_r_color(BORDER)
        .px(px(12.0))
        .py(px(16.0))
        .gap_3()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .child(
                    text("WORKSPACE")
                        .font_family(FONT_DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(10.5))
                        .text_color(MUTED),
                )
                .child(badge("本地", CYAN, CYAN_TINT)),
        )
        .child(view().flex().flex_col().gap_1().w_full().child(nav))
        .child(view().flex_1())
        .child(
            panel()
                .bg(PANEL)
                .p(px(12.0))
                .gap_2()
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view().size(px(7.0)).rounded_full().bg(GREEN))
                        .child(t_body("本地管理模式", 12.0).text_color(TEXT)),
                )
                .child(dynamic(move || -> Vec<AnyElement> {
                    let name = ctx_profile.launcher.get().player_name;
                    let text = if name.trim().is_empty() {
                        "玩家：未设置".to_string()
                    } else {
                        format!("玩家：{}", name.trim())
                    };
                    vec![t_dim(text, 11.0).into_element()]
                }))
                .child(
                    text(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .font_family(FONT_MONO)
                        .text_size(px(10.0))
                        .text_color(MUTED),
                ),
        )
}

fn nav_item(
    icon: &'static str,
    label: &'static str,
    active: bool,
    tour_mode: bool,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .w_full()
        .h(px(46.0))
        .px_3()
        .rounded_xl()
        .bg(if active { CYAN_TINT } else { rgba(0x00000000) })
        .border_1()
        .border_color(if active { CYAN_LINE } else { rgba(0x00000000) })
        .on_press(move || {
            if !tour_mode {
                on_press();
            }
        })
        .hover(|s| s.bg(PANEL_HOVER))
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .size(px(26.0))
                .rounded_lg()
                .bg(if active { CYAN } else { PANEL_ALT })
                .child(
                    text(icon)
                        .font_family(FONT_ICON)
                        .text_size(px(12.0))
                        .text_color(if active { INK } else { TEXT_SOFT }),
                ),
        )
        .child(
            text(label)
                .font_family(FONT_BODY)
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_size(px(13.0))
                .text_color(if active { TEXT } else { TEXT_SOFT }),
        )
        .child(view().flex_1())
        .child(when(active, move || {
            view().w(px(6.0)).h(px(6.0)).rounded_full().bg(CYAN)
        }))
}

fn content(ctx: &UiCtx) -> View {
    let ctx_page = ctx.clone();
    view()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .overflow_hidden()
        .bg(BG)
        .child(dynamic(move || -> Vec<AnyElement> {
            let page = ctx_page.page.get();
            let view = match page {
                Page::Home => home::home_page(&ctx_page),
                Page::Clients => clients::clients_page(&ctx_page),
                Page::Updates => updates::updates_page(&ctx_page),
                Page::Settings => settings::settings_page(&ctx_page),
            };
            vec![view.into_element()]
        }))
}
