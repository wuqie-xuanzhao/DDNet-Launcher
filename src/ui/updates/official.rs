//! 所选客户端的官方历史版本列表、版本说明展开与安装面板。

use crate::models::ClientInstallation;
use crate::official_releases::{supports_official_version_history, OfficialRelease};
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::{OfficialProgressUi, UiCtx};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 渲染所选客户端的官方历史版本面板。
pub(super) fn official_versions_panel(ctx: &UiCtx, selected: Option<&ClientInstallation>) -> View {
    let Some(client) = selected else {
        return panel()
            .w_full()
            .p(px(22.0))
            .gap(px(12.0))
            .child(t_section("官方历史版本"))
            .child(t_dim("请先在左侧选择一个客户端。", 12.0));
    };
    if !supports_official_version_history(&client.client_id) {
        return panel()
            .w_full()
            .p(px(22.0))
            .gap(px(12.0))
            .child(t_section(format!("{} · 更新与历史", client.display_name)))
            .child(t_body(
                "该客户端只使用最新版检查更新链路，不提供官方历史版本列表。",
                12.5,
            ));
    }
    let ctx_load = ctx.clone();
    let loading = ctx.official_loading.get().is_some();
    let installing = ctx.official_installing.get().is_some();
    let has_loaded = ctx
        .official_releases
        .get()
        .is_some_and(|(loaded_client, _)| {
            crate::client_catalog::normalize_client_id(&loaded_client)
                == crate::client_catalog::normalize_client_id(&client.client_id)
        });
    let load_button = if installing {
        btn_secondary_disabled(text("版本列表中…"))
    } else if loading {
        btn_secondary_disabled(text("正在获取…"))
    } else {
        btn_secondary(
            text(if has_loaded {
                "刷新版本列表"
            } else {
                "获取版本列表"
            }),
            move || {
                ctx_load.load_official_releases();
            },
        )
    };
    let ctx_body = ctx.clone();
    let body = dynamic(move || -> Vec<AnyElement> { official_versions_body(&ctx_body) });
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(12.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_3()
                .child(t_section(format!(
                    "{} 官方历史版本",
                    client.display_name
                )))
                .child(load_button),
        )
        .child(t_dim(
            "版本默认折叠；展开后可查看中文摘要与官方英文更新说明。安装到受管版本实例目录，下载通过 SHA-256 校验后解压，不会移动已有客户端。",
            12.0,
        ))
        .child(body)
}

fn official_versions_body(ctx: &UiCtx) -> Vec<AnyElement> {
    let mut items: Vec<AnyElement> = Vec::new();
    if let Some(installing) = ctx.official_installing.get() {
        items.push(install_progress_view(ctx, &installing.0, &installing.1).into_element());
    }
    let Some(selected) = ctx.selected_updates_client() else {
        return items;
    };
    if ctx.official_loading.get().is_some() {
        items.push(t_body("正在获取官方版本列表…", 12.5).into_element());
        return items;
    }
    let Some((loaded_client, result)) = ctx.official_releases.get() else {
        items.push(
            t_body("点击「获取版本列表」查询当前平台可下载的官方版本。", 12.5).into_element(),
        );
        return items;
    };
    if loaded_client != selected.client_id {
        items.push(t_body("客户端已切换，请重新获取版本列表。", 12.5).into_element());
        return items;
    }
    match result {
        Err(error) => items.push(
            view()
                .w_full()
                .p(px(12.0))
                .rounded_lg()
                .bg(RED_TINT)
                .border(px(BORDER_WIDTH))
                .border_color(RED_LINE)
                .child(t_body(format!("获取版本列表失败：{error}"), 12.0).text_color(RED))
                .into_element(),
        ),
        Ok(releases) if releases.is_empty() => items.push(
            t_body(
                format!(
                    "{} 在当前平台没有可用的官方历史版本。",
                    selected.display_name
                ),
                12.5,
            )
            .into_element(),
        ),
        Ok(releases) => {
            let installed = ctx.snapshot.get().clients;
            let expanded = ctx.official_expanded_notes.get();
            for release in releases.iter().take(30) {
                let is_expanded = expanded.iter().any(|item| item == &release.version);
                items.push(release_row(ctx, release, &installed, is_expanded).into_element());
            }
        }
    }
    items
}

fn release_row(
    ctx: &UiCtx,
    release: &OfficialRelease,
    installed: &[ClientInstallation],
    expanded: bool,
) -> View {
    let installed_instance = installed.iter().find(|client| {
        client.client_id == release.client_id
            && client.version.as_deref() == Some(release.version.as_str())
            && client.manager_owned
    });
    let is_installed = installed_instance.is_some();
    let is_default = installed_instance.is_some_and(|client| client.is_default);
    let installing = ctx.official_installing.get().is_some();
    let ctx_toggle = ctx.clone();
    let toggle_version = release.version.clone();
    let toggle_label = if expanded {
        "收起说明"
    } else {
        "更新说明"
    };
    let platform = crate::official_releases::current_platform_id();
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.platform == platform)
        .or_else(|| release.assets.first());
    let size_text = asset
        .and_then(|asset| asset.size)
        .map(format_bytes)
        .unwrap_or_else(|| "大小未知".to_string());
    let file_text = asset
        .map(|asset| asset.file_name.clone())
        .unwrap_or_else(|| "无当前平台资产".to_string());
    let mut badges: Vec<AnyElement> = Vec::new();
    badges.push(if release.prerelease {
        badge("预发布", YELLOW, YELLOW_TINT).into_element()
    } else {
        badge("稳定版", GREEN, GREEN_TINT).into_element()
    });
    if is_installed {
        badges.push(badge("已安装", INK, ACCENT).into_element());
    }
    if is_default {
        badges.push(badge("当前默认", GREEN, GREEN_TINT).into_element());
    }
    let ctx_install = ctx.clone();
    let ctx_default = ctx.clone();
    let version = release.version.clone();
    let install_action = if is_default {
        btn_secondary_disabled(text("当前默认")).into_element()
    } else if let Some(instance) = installed_instance {
        let instance_id = instance.id.clone();
        if installing {
            btn_secondary_disabled(text("安装中…")).into_element()
        } else {
            btn_primary(text("设为默认"), move || {
                ctx_default.request(BackendRequest::SetDefaultClient {
                    id: instance_id.clone(),
                });
            })
            .into_element()
        }
    } else if installing {
        btn_secondary_disabled(text("安装中…")).into_element()
    } else {
        btn_secondary(text("安装版本"), move || {
            ctx_install.install_official_release(&version);
        })
        .into_element()
    };
    let mut card = panel()
        .w_full()
        .bg(TINT_07)
        .p(px(14.0))
        .gap(px(8.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_3()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(t_section(format!("v{}", release.version)))
                        .child(t_dim(file_text, 11.0).number_of_lines(1u32).truncate())
                        .children(badges),
                )
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(btn_quiet(text(toggle_label), move || {
                            ctx_toggle.toggle_official_notes(&toggle_version);
                        }))
                        .child(install_action),
                ),
        )
        .child(t_dim(
            format!(
                "{} · {} · 安装到受管实例 instances/{}/{}",
                client_label(&release.client_id),
                size_text,
                release.client_id,
                release.version
            ),
            11.0,
        ));
    if expanded {
        card = card.child(release_notes_view(release));
    }
    card
}

fn release_notes_view(release: &OfficialRelease) -> View {
    let mut items: Vec<AnyElement> = Vec::new();
    if let Some(summary) = release.release_notes_zh.as_deref() {
        items.push(t_dim("中文摘要", 10.5).text_color(ACCENT).into_element());
        items.push(t_body(summary.to_string(), 12.0).into_element());
    } else {
        items.push(t_dim("该版本暂无内置中文摘要，下面显示官方英文原文。", 11.0).into_element());
    }
    if let Some(notes) = release.release_notes.as_deref() {
        items.push(t_dim("官方更新说明（英文原文）", 10.5).into_element());
        let lines: Vec<AnyElement> = notes
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                text(line.to_string())
                    .font_family(FONT_BODY)
                    .text_size(px(11.0))
                    .text_color(TEXT_SOFT)
                    .w_full()
                    .into_element()
            })
            .collect();
        items.push(
            view()
                .w_full()
                .max_h(px(240.0))
                .child(
                    scroll().scrollbar(false).w_full().child(
                        view()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .w_full()
                            .children(lines),
                    ),
                )
                .into_element(),
        );
    } else if release.release_notes_zh.is_none() {
        items.push(t_dim("官方未提供该版本的更新说明。", 11.0).into_element());
    }
    view()
        .w_full()
        .p(px(12.0))
        .rounded_lg()
        .bg(PANEL_ALT)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER)
        .gap(px(6.0))
        .children(items)
}

fn install_progress_view(ctx: &UiCtx, client_id: &str, version: &str) -> View {
    let progress: Option<OfficialProgressUi> = ctx.official_progress.get();
    let (fraction, detail) = match progress {
        Some(progress) if progress.client_id == client_id && progress.version == version => {
            (progress.progress.clamp(0.0, 1.0), progress.detail)
        }
        _ => (
            0.0,
            format!("正在准备 {} v{}…", client_label(client_id), version),
        ),
    };
    view()
        .w_full()
        .p(px(12.0))
        .rounded_lg()
        .bg(ACCENT_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(ACCENT_LINE)
        .gap_2()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .child(t_body(detail, 12.0).text_color(ACCENT))
                .child(
                    text(format!("{:.0}%", fraction * 100.0))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(12.0))
                        .text_color(ACCENT),
                ),
        )
        .child(progress_bar(move || fraction, ACCENT, 5.0))
}

fn client_label(client_id: &str) -> &'static str {
    match client_id {
        "ddnet" => "DDNet",
        "teeworlds" => "Teeworlds",
        _ => "客户端",
    }
}
