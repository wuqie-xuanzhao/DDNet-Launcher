//! 主界面导览：真实主界面背景 + 内容区遮罩 + 停靠说明卡。

use super::shell::{shell_parts, SIDEBAR_WIDTH};
use super::state::{Page, UiCtx};
use super::theme::*;
use crate::onboarding::{TourStop, TourStop as Stop};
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
        .bg(BG)
        .child(sidebar)
        .child(content)
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .left(px(SIDEBAR_WIDTH))
                .right(px(0.0))
                .bottom(px(0.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .bg(OVERLAY)
                .pb(px(26.0))
                .on_press(|| {})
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
    let mut dots = Vec::new();
    for position in 0..total {
        let current = position == index;
        dots.push(
            view()
                .h(px(7.0))
                .w(px(if current { 22.0 } else { 7.0 }))
                .rounded_full()
                .bg(if current { CYAN } else { BORDER_STRONG }),
        );
    }
    panel()
        .w(px(540.0))
        .bg(rgb(0x0d141c))
        .border_color(CYAN_LINE)
        .rounded_3xl()
        .p(px(24.0))
        .gap_4()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(36.0))
                        .rounded_xl()
                        .bg(CYAN_TINT)
                        .border_1()
                        .border_color(CYAN_LINE)
                        .child(
                            text("◎")
                                .font_family(FONT_ICON)
                                .text_size(px(15.0))
                                .text_color(CYAN),
                        ),
                )
                .child(
                    text(format!("熟悉界面 · {}/{}", index + 1, total))
                        .font_family(FONT_BODY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(11.5))
                        .text_color(MUTED),
                ),
        )
        .child(t_title(stop.title(), 21.0))
        .child(t_body(stop.body(), 13.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .children(dots),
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
                        .gap_3()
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

fn set_stop(ctx: &UiCtx, stop: Stop) {
    ctx.update_launcher(|state| {
        state.tour_stop = stop;
    });
    let page = match stop {
        Stop::Home => Page::Home,
        Stop::Clients => Page::Clients,
        Stop::Updates => Page::Updates,
        Stop::Settings => Page::Settings,
    };
    ctx.page.set(page);
}
