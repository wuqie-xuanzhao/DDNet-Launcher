//! 启动台页面：左侧主卡片与右侧游玩历史同高铺满内容区。

use super::shell::PAGE_TOP_PADDING;
use super::state::UiCtx;
use super::theme::*;
use nsh_core::prelude::*;

mod date;
mod hero;
mod playtime;

pub(crate) use date::weekday_cn;

/// 左侧主卡片占内容区宽度的固定比例，窗口缩放时保持比例。
const HERO_WIDTH_RATIO: f32 = 0.36;

/// 启动台页面。
pub(crate) fn home_page(ctx: &UiCtx) -> View {
    let ctx_content = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(t_title("启动台", 28.0))
        .child(dynamic(move || -> Vec<AnyElement> {
            vec![home_content(&ctx_content).into_element()]
        }))
}

fn home_content(ctx: &UiCtx) -> View {
    let _clock_tick = ctx.clock_tick.get();
    let snapshot = ctx.snapshot.get();
    let launching = ctx.launching.get();
    view()
        .flex()
        .flex_row()
        .items_stretch()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .gap(px(18.0))
        .child(
            hero::hero_card(ctx, &snapshot, launching)
                .basis(relative(HERO_WIDTH_RATIO))
                .flex_shrink(0.0)
                .h_full(),
        )
        .child(
            playtime::playtime_panel(ctx, &snapshot.playtime)
                .flex_1()
                .min_w(px(0.0))
                .h_full(),
        )
}
