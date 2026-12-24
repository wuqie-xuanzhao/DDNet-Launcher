//! 更新页：左侧客户端选择栏 + 右侧所选客户端内容区。

use crate::models::{ClientHealth, ClientInstallation};
use crate::ui::icons::{icon, Icon};
use crate::ui::shell::PAGE_TOP_PADDING;
use crate::ui::state::{ToastTone, UiCtx};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 更新与下载页面。
pub(super) fn updates_page(ctx: &UiCtx) -> View {
    let ctx_content = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_title("更新与下载", 28.0))
                .child(t_body(
                    "按客户端区分更新检查、下载校验、历史版本与安装记录。",
                    13.0,
                )),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(16.0))
                .w_full()
                .child(client_sidebar(ctx))
                .child(
                    scroll()
                        .scrollbar(false)
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .w_full()
                        .child(dynamic(move || -> Vec<AnyElement> {
                            vec![super::updates_content(&ctx_content).into_element()]
                        })),
                ),
        )
}

/// 更新页左侧的客户端分组（同一 client_id 下的多个版本实例）。
struct UpdatesClientGroup {
    client_id: String,
    display_name: String,
    clients: Vec<ClientInstallation>,
}

fn client_sidebar(ctx: &UiCtx) -> View {
    let ctx_list = ctx.clone();
    panel()
        .w(px(226.0))
        .h_full()
        .flex_shrink_0()
        .p(px(12.0))
        .gap(px(10.0))
        .child(t_section("客户端"))
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    sidebar_rows(&ctx_list)
                })),
        )
}

fn sidebar_rows(ctx: &UiCtx) -> Vec<AnyElement> {
    let snapshot = ctx.snapshot.get();
    if snapshot.clients.is_empty() {
        return vec![
            t_dim("还没有客户端。先到客户端管理扫描或导入已有目录。", 11.5).into_element(),
        ];
    }
    let mut groups: Vec<UpdatesClientGroup> = Vec::new();
    for client in snapshot.clients.iter().cloned() {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.client_id == client.client_id)
        {
            group.clients.push(client);
        } else {
            groups.push(UpdatesClientGroup {
                client_id: client.client_id.clone(),
                display_name: client.display_name.clone(),
                clients: vec![client],
            });
        }
    }
    let default_group = snapshot
        .default_client
        .as_ref()
        .map(|client| client.client_id.clone());
    groups.sort_by(|left, right| {
        let left_default = default_group.as_deref() == Some(left.client_id.as_str());
        let right_default = default_group.as_deref() == Some(right.client_id.as_str());
        right_default
            .cmp(&left_default)
            .then_with(|| left.display_name.cmp(&right.display_name))
    });
    let expanded = ctx.updates_expanded_clients.get();
    let selected = ctx.updates_selected_client.get();
    let mut rows = Vec::new();
    for mut group in groups {
        group.clients.sort_by(|left, right| {
            right
                .is_default
                .cmp(&left.is_default)
                .then_with(|| compare_versions(right.version.as_deref(), left.version.as_deref()))
        });
        let is_expanded = expanded.iter().any(|id| id == &group.client_id);
        let selected_in_group = group
            .clients
            .iter()
            .any(|client| selected.as_deref() == Some(client.id.as_str()));
        rows.push(group_header(ctx, &group, is_expanded, selected_in_group).into_element());
        if is_expanded {
            for client in &group.clients {
                let selected_instance = selected.as_deref() == Some(client.id.as_str());
                rows.push(instance_item(ctx, client, selected_instance).into_element());
            }
        }
    }
    rows
}

fn group_header(
    ctx: &UiCtx,
    group: &UpdatesClientGroup,
    expanded: bool,
    selected_in_group: bool,
) -> View {
    let ctx_click = ctx.clone();
    let toggle_id = group.client_id.clone();
    let representative_id = group
        .clients
        .iter()
        .find(|client| client.is_default)
        .or_else(|| group.clients.first())
        .map(|client| client.id.clone());
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap_2()
        .px(px(9.0))
        .py(px(8.0))
        .rounded_xl()
        .bg(if selected_in_group {
            ACCENT_TINT
        } else {
            TINT_06
        })
        .border(px(BORDER_WIDTH))
        .border_color(if selected_in_group {
            ACCENT_LINE
        } else {
            BORDER
        })
        .role(AccessibilityRole::Button)
        .label(format!("更新页面选择客户端分组 {}", group.display_name))
        .window_drag(false)
        .on_press(move || {
            if ctx_click.official_installing.get_untracked().is_some() {
                ctx_click.notify(
                    ToastTone::Info,
                    "官方版本下载或安装进行中，请等待当前任务完成。".to_string(),
                );
                return;
            }
            if selected_in_group {
                ctx_click.toggle_updates_group(&toggle_id);
            } else if let Some(id) = representative_id.as_deref() {
                ctx_click.select_updates_client(id);
            }
        })
        .child(group_header_content(group, expanded))
        .child(badge(group.clients.len().to_string(), TEXT_SOFT, TINT_12))
}

fn group_header_content(group: &UpdatesClientGroup, expanded: bool) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_1()
        .min_w(px(0.0))
        .child(icon(
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            14.0,
            TEXT_SOFT,
        ))
        .child(
            t_body(group.display_name.clone(), 12.5)
                .text_color(TEXT)
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1u32)
                .truncate(),
        )
}

fn instance_item(ctx: &UiCtx, client: &ClientInstallation, selected: bool) -> View {
    let ctx_click = ctx.clone();
    let id = client.id.clone();
    let healthy = client.health == ClientHealth::Ok;
    view()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w_full()
        .pl(px(26.0))
        .pr(px(9.0))
        .py(px(7.0))
        .rounded_lg()
        .bg(if selected { TINT_12 } else { TRANSPARENT })
        .border(px(BORDER_WIDTH))
        .border_color(if selected { ACCENT_LINE } else { TRANSPARENT })
        .role(AccessibilityRole::Button)
        .label(format!(
            "更新页面选择 {} {}",
            client.display_name,
            client.version.as_deref().unwrap_or("未知版本")
        ))
        .window_drag(false)
        .on_press(move || {
            ctx_click.select_updates_client(&id);
        })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_2()
                .child(
                    t_body(
                        format!("v{}", client.version.as_deref().unwrap_or("未知")),
                        11.5,
                    )
                    .text_color(if selected { TEXT } else { TEXT_SOFT })
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .number_of_lines(1u32)
                    .truncate(),
                )
                .child(if client.is_default {
                    badge("默认", INK, ACCENT).into_element()
                } else {
                    view().into_element()
                }),
        )
        .child(
            t_dim(
                if healthy {
                    client.install_dir.clone()
                } else {
                    format!("{} · 目录异常", client.install_dir)
                },
                10.0,
            )
            .number_of_lines(1u32)
            .truncate(),
        )
}

fn compare_versions(left: Option<&str>, right: Option<&str>) -> std::cmp::Ordering {
    fn parts(version: &str) -> Vec<u32> {
        version
            .trim_start_matches('v')
            .split(|ch: char| !ch.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse().ok())
            .collect()
    }
    parts(left.unwrap_or_default()).cmp(&parts(right.unwrap_or_default()))
}
