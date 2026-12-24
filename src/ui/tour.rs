//! 主界面导览：真实主界面背景 + 内容区遮罩 + 停靠说明卡。

use super::icons::Icon;
use super::shell::{shell_parts, CONTENT_GAP, SHELL_PADDING, SIDEBAR_WIDTH};
use super::state::UiCtx;
use super::theme::*;
use crate::onboarding::TourStop;
use nsh_core::prelude::*;

/// 导览页完整视图。
pub(crate) fn tour_view(ctx: &UiCtx) -> View {
    let stop = ctx.launcher.get_untracked().tour_stop;
    let (sidebar, content) = shell_parts(ctx, true);
    view()
        .size_full()
        .flex()
        .flex_row()
        .relative()
        .p(px(SHELL_PADDING))
        .gap(px(CONTENT_GAP))
        .child(sidebar)
        .child(content)
        .child(
            view()
                .absolute()
                .top(px(SHELL_PADDING))
                .left(px(SHELL_PADDING + SIDEBAR_WIDTH + CONTENT_GAP))
                .right(px(SHELL_PADDING))
                .bottom(px(SHELL_PADDING))
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .rounded_3xl()
                .overflow_hidden()
                .bg(OVERLAY)
                .px(px(24.0))
                .pb(px(28.0))
                .on_press(|| {})
                .window_drag(false)
                .child(tour_card(ctx, stop)),
        )
}

fn tour_card(ctx: &UiCtx, stop: TourStop) -> View {
    let index = stop.index();
    let total = TourStop::ALL.len();
    let ctx_finish = ctx.clone();
    let ctx_prev = ctx.clone();
    let ctx_next = ctx.clone();
    let previous = stop.previous();
    let next = stop.next();
    let next_label = if next.is_some() {
        "下一步"
    } else {
        "完成"
    };
    panel()
        .window_drag(false)
        .w(px(540.0))
        .bg(POPUP)
        .border_color(BORDER_STRONG)
        .rounded_3xl()
        .p(px(24.0))
        .gap(px(14.0))
        .shadow_2xl()
        .child(
            // 导览切换即时替换说明内容；卡片与底部按钮保持静止。
            view()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .w_full()
                .child(tour_header(stop, index, total))
                .child(t_title(stop.title(), 22.0))
                .child(t_body(stop.body(), 13.0))
                .child(tour_dots(index, total)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_3()
                .child(btn_quiet(text("结束导览"), move || {
                    ctx_finish.update_launcher(|state| state.advance());
                }))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(match previous {
                            Some(prev) => {
                                btn_secondary(text("上一步"), move || set_stop(&ctx_prev, prev))
                                    .into_element()
                            }
                            None => view().into_element(),
                        })
                        .child(btn_primary(text(next_label), move || match next {
                            Some(following) => set_stop(&ctx_next, following),
                            None => {
                                ctx_next.update_launcher(|state| state.advance());
                            }
                        })),
                ),
        )
}

fn tour_header(stop: TourStop, index: usize, total: usize) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(icon_tile(stop_icon(stop), 36.0))
        .child(
            text(format!("熟悉界面 · {} / {}", index + 1, total))
                .font_family(FONT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.0))
                .text_color(MUTED),
        )
}

fn tour_dots(index: usize, total: usize) -> View {
    let mut dots = Vec::new();
    for position in 0..total {
        let current = position == index;
        dots.push(
            view().w(px(22.0)).h(px(7.0)).child(
                view()
                    .h(px(7.0))
                    .w(px(if current { 22.0 } else { 7.0 }))
                    .rounded_full()
                    .bg(if current { ACCENT } else { TINT_2E }),
            ),
        );
    }
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .children(dots)
}

fn stop_icon(stop: TourStop) -> Icon {
    match stop {
        TourStop::Home => Icon::Play,
        TourStop::Clients => Icon::Grid,
        TourStop::Updates => Icon::Refresh,
        TourStop::Settings => Icon::Settings,
    }
}

fn set_stop(ctx: &UiCtx, stop: TourStop) {
    ctx.update_launcher(|state| {
        state.tour_stop = stop;
    });
    ctx.go_to_page(match stop {
        TourStop::Home => super::state::Page::Home,
        TourStop::Clients => super::state::Page::Clients,
        TourStop::Updates => super::state::Page::Updates,
        TourStop::Settings => super::state::Page::Settings,
    });
}
