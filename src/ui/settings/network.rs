//! 设置页「网络与下载」分区。

use super::{
    draft_area, draft_changed, draft_input, setting_divider, setting_label_marked, setting_note,
    setting_row_layout, setting_stack_row_layout, t_group, update_draft,
    SETTINGS_INLINE_INPUT_WIDTH,
};
use crate::models::NetworkRouteMode;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

fn network_route_selector(ctx: &UiCtx) -> AnyElement {
    let ctx_mode = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let mode = ctx_mode.settings_draft.get().route_mode;
        let ctx_direct = ctx_mode.clone();
        let ctx_auto = ctx_mode.clone();
        let ctx_proxy = ctx_mode.clone();
        vec![segmented_control(
            300.0,
            vec![
                (
                    "直连",
                    mode == NetworkRouteMode::Direct,
                    Box::new(move || {
                        update_draft(&ctx_direct, |draft| {
                            draft.route_mode = NetworkRouteMode::Direct;
                        })
                    }),
                ),
                (
                    "自动检测",
                    mode == NetworkRouteMode::AutoDetect,
                    Box::new(move || {
                        update_draft(&ctx_auto, |draft| {
                            draft.route_mode = NetworkRouteMode::AutoDetect;
                        })
                    }),
                ),
                (
                    "本地代理",
                    mode == NetworkRouteMode::LocalProxy,
                    Box::new(move || {
                        update_draft(&ctx_proxy, |draft| {
                            draft.route_mode = NetworkRouteMode::LocalProxy;
                        })
                    }),
                ),
            ],
        )
        .into_element()]
    })
    .into_element()
}

/// 设置页「网络与下载」分区。
pub(super) fn network_section(ctx: &UiCtx) -> View {
    let mode_selector = network_route_selector(ctx);
    let proxy_condition = {
        let ctx = ctx.clone();
        move || ctx.settings_draft.get().route_mode == NetworkRouteMode::LocalProxy
    };
    let proxy_branch = {
        let ctx = ctx.clone();
        move || {
            view()
                .w_full()
                .child(setting_divider())
                .child(setting_row_layout(
                    setting_label_marked(
                        "本地代理地址",
                        "支持 http://、https:// 代理地址，例如 http://127.0.0.1:7890。",
                        draft_changed(&ctx, |draft, saved| draft.proxy_url != saved.proxy_url),
                    ),
                    draft_input(
                        &ctx,
                        "http://127.0.0.1:7890",
                        |draft| draft.proxy_url.clone(),
                        |draft, value| draft.proxy_url = value,
                    )
                    .w(px(SETTINGS_INLINE_INPUT_WIDTH)),
                ))
        }
    };
    let card = panel()
        .w_full()
        .child(setting_row_layout(
            setting_label_marked(
                "网络路由",
                "直连最快；网络受限时可选择自动检测系统代理或本地代理。",
                draft_changed(ctx, |draft, saved| draft.route_mode != saved.route_mode),
            ),
            mode_selector,
        ))
        .child(when(proxy_condition, proxy_branch))
        .child(setting_divider())
        .child(setting_stack_row_layout(
            setting_label_marked(
                "额外信任的下载 host",
                "每行一个域名，仅作为基线白名单的补充；仍会拒绝私网地址和 IP 直连。",
                draft_changed(ctx, |draft, saved| {
                    draft.extra_trusted_hosts != saved.extra_trusted_hosts
                }),
            ),
            draft_area(
                ctx,
                "例如 ghproxy.example.com",
                72.0,
                |draft| draft.extra_trusted_hosts.clone(),
                |draft, value| draft.extra_trusted_hosts = value,
            ),
        ))
        .child(setting_divider())
        .child(setting_stack_row_layout(
            setting_label_marked(
                "公共反代前缀",
                "每行一个前缀，留空时使用内置默认列表。下载时会并发竞速并自动回退。",
                draft_changed(ctx, |draft, saved| {
                    draft.mirror_prefixes != saved.mirror_prefixes
                }),
            ),
            draft_area(
                ctx,
                "例如 https://gh-proxy.example/",
                72.0,
                |draft| draft.mirror_prefixes.clone(),
                |draft, value| draft.mirror_prefixes = value,
            ),
        ));
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(t_group("网络与下载"))
        .child(card)
        .child(setting_note(
            "只影响启动器自己发起的 manifest、更新检查与安装包下载请求。",
        ))
}
