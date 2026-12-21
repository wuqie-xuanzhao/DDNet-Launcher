//! 首次运行引导：欢迎、认识、昵称、告别，以及页面框架。

use super::locate::locate_view;
use super::state::{Page, ToastTone, UiCtx, UiPhase};
use super::theme::*;
use super::tour::tour_view;
use crate::onboarding::OnboardingStep;
use nsh_core::prelude::*;
use time::OffsetDateTime;

/// 跳过整个引导并进入主界面。
pub(crate) fn skip_onboarding(ctx: &UiCtx) {
    ctx.update_launcher(|state| state.skip());
    ctx.phase.set(UiPhase::Main);
    ctx.page.set(Page::Home);
    ctx.refresh();
}

/// 进入主界面（感谢页完成）。
fn complete_onboarding(ctx: &UiCtx) {
    ctx.update_launcher(|state| state.advance());
    ctx.phase.set(UiPhase::Main);
    ctx.page.set(Page::Home);
    ctx.refresh();
}

/// 引导内容区域视图。
pub(crate) fn onboarding_view(ctx: &UiCtx) -> View {
    let ctx = ctx.clone();
    view()
        .size_full()
        .flex()
        .bg(BG)
        .child(dynamic(move || -> Vec<AnyElement> {
            let step = ctx.launcher.get().onboarding_step;
            let page = match step {
                OnboardingStep::Offer | OnboardingStep::NotOffered => offer_view(&ctx),
                OnboardingStep::Introduction => introduction_view(&ctx),
                OnboardingStep::Profile => profile_view(&ctx),
                OnboardingStep::Locate => locate_view(&ctx),
                OnboardingStep::Tour => tour_view(&ctx),
                OnboardingStep::Farewell => farewell_view(&ctx),
                OnboardingStep::Completed | OnboardingStep::Skipped => offer_view(&ctx),
            };
            vec![page.into_element()]
        }))
}

/// 引导页框架：可选步骤条 + 标题区 + 可滚动内容 + 底部操作条。
pub(crate) fn onboarding_frame(
    progress: Option<usize>,
    title: &'static str,
    subtitle: &'static str,
    badge_text: &'static str,
    body: impl IntoElement,
    footer_left: impl IntoElement,
    footer_right: impl IntoElement,
) -> View {
    view()
        .size_full()
        .flex()
        .flex_col()
        .bg(BG)
        .px(px(56.0))
        .pt(px(22.0))
        .pb(px(30.0))
        .gap(px(18.0))
        .child(match progress {
            Some(current) => step_bar(current).into_element(),
            None => view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .h(px(38.0))
                .child(view().w(px(6.0)).h(px(6.0)).rounded_full().bg(CYAN))
                .child(
                    text(badge_text)
                        .font_family(FONT_DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(11.5))
                        .text_color(CYAN),
                )
                .into_element(),
        })
        .child(
            view()
                .flex()
                .flex_col()
                .gap_2()
                .child(t_title(title, 27.0))
                .child(t_body(subtitle, 13.0)),
        )
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(view().flex().flex_col().w_full().pb(px(10.0)).child(body)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_4()
                .child(footer_left)
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(footer_right),
                ),
        )
}

/// 四段步骤条。
fn step_bar(current: usize) -> View {
    const LABELS: [&str; 4] = ["1 认识", "2 昵称", "3 客户端", "4 熟悉界面"];
    let mut segments = Vec::new();
    for (index, label) in LABELS.iter().enumerate() {
        let bar_color = if index == current {
            CYAN
        } else if index < current {
            rgba(0x41f2ff55)
        } else {
            BORDER_STRONG
        };
        let label_color = if index == current { TEXT } else { MUTED };
        segments.push(
            view()
                .flex()
                .flex_col()
                .flex_1()
                .gap_2()
                .child(view().w_full().h(px(3.0)).rounded_full().bg(bar_color))
                .child(
                    text(*label)
                        .font_family(FONT_BODY)
                        .text_size(px(11.0))
                        .text_color(label_color),
                ),
        );
    }
    view().flex().flex_row().w_full().gap_2().children(segments)
}

/// 欢迎页（Offer）。
fn offer_view(ctx: &UiCtx) -> View {
    let ctx_skip = ctx.clone();
    let ctx_start = ctx.clone();
    let cards = [
        (
            "◈",
            "认识启动器",
            "了解 DDNet Manager 能做什么，以及它替你管理哪些东西。",
        ),
        (
            "⌖",
            "定位客户端",
            "自动寻找本机已有的 DDNet 客户端，或者下载一份新的官方版本。",
        ),
        (
            "↧",
            "更新与回滚",
            "检查客户端更新、下载校验、安装并保留上一版本用于回滚。",
        ),
        (
            "◎",
            "熟悉界面",
            "用几步快速认识启动页、客户端、更新和设置。",
        ),
    ];
    let mut grid_rows: Vec<View> = Vec::new();
    for pair in cards.chunks(2) {
        let mut cells: Vec<View> = Vec::new();
        for (icon, title, description) in pair {
            cells.push(offer_card(icon, title, description));
        }
        grid_rows.push(view().flex().flex_row().gap_3().w_full().children(cells));
    }
    onboarding_frame(
        None,
        "欢迎来到 DDNet Manager",
        "一分钟完成首次设置：找到或准备好客户端，然后按你的习惯启动游戏。",
        "首次设置 · 约 1 分钟",
        view()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .children(grid_rows),
        btn_quiet(text("跳过"), move || skip_onboarding(&ctx_skip)),
        btn_primary(text("开始引导"), move || {
            // Offer -> Introduction
            ctx_start.update_launcher(|state| state.begin());
        }),
    )
}

fn offer_card(icon: &'static str, title: &'static str, description: &'static str) -> View {
    panel()
        .flex_1()
        .min_h(px(112.0))
        .p(px(18.0))
        .gap_2()
        .hover(|s| s.bg(CYAN_TINT).border_color(CYAN_LINE))
        .child(icon_tile(icon, 38.0))
        .child(t_section(title))
        .child(t_dim(description, 12.0))
}

fn icon_tile(icon: &'static str, size: f32) -> View {
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_xl()
        .bg(CYAN_TINT)
        .border_1()
        .border_color(CYAN_LINE)
        .child(
            text(icon)
                .font_family(FONT_ICON)
                .text_size(px(size * 0.44))
                .text_color(CYAN),
        )
}

/// 认识启动器（Introduction）。
fn introduction_view(ctx: &UiCtx) -> View {
    let ctx_skip = ctx.clone();
    let ctx_back = ctx.clone();
    let ctx_next = ctx.clone();
    let cards = [
        (
            "▶",
            "一键启动",
            "选中默认客户端后，从启动台直接打开游戏；关闭面板与退出后唤起都可配置。",
        ),
        (
            "▦",
            "客户端管理",
            "扫描常见安装位置或全盘回退，手动添加已有目录，随时切换默认客户端。",
        ),
        (
            "↻",
            "更新与回滚",
            "检查上游更新、下载并校验安装包，保留上一版本，必要时可以回滚。",
        ),
    ];
    onboarding_frame(
        Some(0),
        "把 DDNet 管得更清楚",
        "你不必记住每个客户端装在哪里，也不用反复手动解压更新包。",
        "",
        view()
            .flex()
            .flex_row()
            .gap_3()
            .w_full()
            .children(cards.into_iter().map(|(icon, title, description)| {
                panel()
                    .flex_1()
                    .min_h(px(176.0))
                    .p(px(20.0))
                    .gap_3()
                    .child(icon_tile(icon, 42.0))
                    .child(t_section(title))
                    .child(t_dim(description, 12.0))
            })),
        btn_quiet(text("跳过引导"), move || skip_onboarding(&ctx_skip)),
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(btn_secondary(text("上一步"), move || {
                ctx_back.update_launcher(|state| state.back())
            }))
            .child(btn_primary(text("下一步"), move || {
                ctx_next.update_launcher(|state| state.advance())
            })),
    )
}

/// 设置玩家昵称。
fn profile_view(ctx: &UiCtx) -> View {
    let ctx_skip = ctx.clone();
    let ctx_back = ctx.clone();
    let ctx_next = ctx.clone();
    let ctx_input = ctx.clone();
    let ctx_count = ctx.clone();
    let input = text_input(ctx.profile_name, "例如：DDNet Player", move |value| {
        ctx_input.profile_name.set(value);
    })
    .max_length(15u32);
    let body = view().w_full().flex().justify_center().pt(px(6.0)).child(
        panel()
            .w(px(540.0))
            .p(px(24.0))
            .gap_4()
            .child(
                view()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(t_section("启动器昵称"))
                    .child(t_dim(
                        "会显示在启动页和告别页；也可以留空，之后随时能在设置里修改。",
                        12.0,
                    )),
            )
            .child(input)
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .child(dynamic(move || -> Vec<AnyElement> {
                        let name = ctx_count.profile_name.get();
                        let length = name.chars().count();
                        let warning = if name.chars().any(char::is_control) {
                            "不能包含换行或控制字符"
                        } else if length == 0 {
                            "留空也可以，直接进入下一步"
                        } else if name.contains(' ') {
                            "包含空格的名字在部分服务器可能被截断"
                        } else {
                            "这个名字也会作为 DDNet 玩家名参考"
                        };
                        vec![t_dim(warning, 11.5).into_element()]
                    }))
                    .child(
                        text(move || {
                            format!("{} / 15", ctx_count.profile_name.get().chars().count())
                        })
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(MUTED),
                    ),
            ),
    );
    onboarding_frame(
        Some(1),
        "先给自己起个名字",
        "只是一个启动器内昵称，不会上传到任何服务器。",
        "",
        body,
        btn_quiet(text("跳过引导"), move || skip_onboarding(&ctx_skip)),
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(btn_secondary(text("上一步"), move || {
                ctx_back.update_launcher(|state| state.back())
            }))
            .child(btn_primary(text("下一步"), move || {
                let name = ctx_next.profile_name.get_untracked().trim().to_string();
                if name.chars().count() > 15 {
                    ctx_next.notify(ToastTone::Error, "昵称不能超过 15 个字符。".to_string());
                    return;
                }
                if name.chars().any(char::is_control) {
                    ctx_next.notify(ToastTone::Error, "昵称不能包含控制字符。".to_string());
                    return;
                }
                ctx_next.update_launcher(|state| {
                    state.player_name = name;
                    state.advance();
                });
                let target = ctx_next.prepare_target.get_untracked();
                ctx_next.request(super::backend_bridge::BackendRequest::ProbeDisk { path: target });
            })),
    )
}

/// 告别页（Farewell）。
fn farewell_view(ctx: &UiCtx) -> View {
    let ctx_done = ctx.clone();
    let name = ctx.launcher.get().player_name;
    let greeting = greeting_for_hour(current_hour());
    let salutation = if name.trim().is_empty() {
        format!("{greeting}！")
    } else {
        format!("{greeting}，{}！", name.trim())
    };
    view()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(BG)
        .child(
            panel()
                .w(px(480.0))
                .p(px(30.0))
                .items_center()
                .gap_4()
                .child(logo_mark(64.0))
                .child(t_title(salutation, 24.0).text_center())
                .child(t_body("一切准备就绪，祝你玩得开心。", 13.5).text_center())
                .child(
                    t_dim(
                        "之后想调整启动行为、更新源或客户端目录，都可以在「设置」里找到。",
                        12.0,
                    )
                    .text_center(),
                )
                .child(view().h(px(4.0)).w(px(48.0)).rounded_full().bg(CYAN_LINE))
                .child(btn_primary(text("进入主界面"), move || {
                    complete_onboarding(&ctx_done)
                })),
        )
}

/// 当前本地小时。
fn current_hour() -> u32 {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .hour() as u32
}

/// 按时段返回问候语。
pub(crate) fn greeting_for_hour(hour: u32) -> &'static str {
    match hour {
        0..=4 => "夜深了",
        5..=8 => "早上好",
        9..=11 => "上午好",
        12..=13 => "中午好",
        14..=17 => "下午好",
        18..=22 => "晚上好",
        _ => "夜深了",
    }
}
