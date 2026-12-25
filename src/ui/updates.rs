//! 更新与下载页面：客户端更新检查、下载/安装进度、恢复任务与安装历史。

use super::backend_bridge::{AppSnapshot, BackendRequest};
use super::state::{Page, UiCtx};
use super::theme::*;
use crate::models::{
    CheckClientUpdateRequest, ClientInstallation, ClientUpdateCheck, DownloadCacheState,
    DownloadJob, DownloadJobRecovery, DownloadJobStatus, InstallHistoryRecord,
    InstallHistoryStatus, StartUpdateDownloadRequest, UpdateAction, UpdateCheckReason,
    UpdateSourceKind,
};
use nsh_core::prelude::*;

mod layout;
mod official;

/// 更新与下载页面。
pub(crate) fn updates_page(ctx: &UiCtx) -> View {
    layout::updates_page(ctx)
}

pub(super) fn updates_content(ctx: &UiCtx) -> View {
    let snapshot = ctx.snapshot.get();
    let selected_id = ctx.updates_selected_client.get();
    let selected = selected_id
        .as_deref()
        .and_then(|id| snapshot.clients.iter().find(|client| client.id == id));
    let selected_id = selected.map(|client| client.id.as_str());
    view()
        .flex()
        .flex_col()
        .gap_4()
        .w_full()
        .pb(px(12.0))
        .child(update_check_panel(ctx, selected))
        .child(official::official_versions_panel(ctx, selected))
        .child(download_panel(ctx, &snapshot, selected_id))
        .child(history_panel(ctx, &snapshot, selected))
}

fn update_check_panel(ctx: &UiCtx, selected: Option<&ClientInstallation>) -> View {
    let checking = ctx.update_checking.get();
    let channel = ctx.channel.get();
    let result = ctx.update_result.get();
    let launcher = ctx.launcher.get();
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(
        view()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .gap_3()
            .child(t_section("客户端更新"))
            .child(channel_selector(ctx, &channel))
            .into_element(),
    );
    if launcher.use_manifest_source {
        let url = if launcher.manifest_url.trim().is_empty() {
            "未填写 manifest 地址，请先到设置里填写。".to_string()
        } else {
            format!(
                "当前更新源：自维护 manifest（{}）",
                launcher.manifest_url.trim()
            )
        };
        children.push(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .p(px(10.0))
                .rounded_lg()
                .bg(YELLOW_TINT)
                .child(t_body(url, 11.5).text_color(YELLOW))
                .child(btn_quiet(text("去设置"), {
                    let ctx_settings = ctx.clone();
                    move || ctx_settings.go_to_page(Page::Settings)
                }))
                .into_element(),
        );
    }
    match selected {
        None => {
            let ctx_clients = ctx.clone();
            children.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap_3()
                    .child(t_dim(
                        "还没有默认客户端，先到「客户端管理」设置一个。",
                        12.0,
                    ))
                    .child(btn_secondary(text("去设置默认客户端"), move || {
                        ctx_clients.go_to_page(Page::Clients)
                    }))
                    .into_element(),
            );
        }
        Some(client) => {
            let ctx_check = ctx.clone();
            let client_for_button = client.clone();
            let channel_for_check = channel.clone();
            let check_button = if checking {
                btn_secondary_disabled(text("正在检查更新…"))
            } else {
                btn_primary(text("检查更新"), move || {
                    if ctx_check.update_checking.get_untracked() {
                        return;
                    }
                    start_client_update_check(&ctx_check, &client_for_button, &channel_for_check);
                })
            };
            children.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap_4()
                    .child(
                        view()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .child(
                                t_body(client.display_name.clone(), 14.0)
                                    .text_color(TEXT)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(t_dim(
                                format!(
                                    "当前版本 {} · 渠道 {} · {}",
                                    client.version.as_deref().unwrap_or("未知"),
                                    channel_label(&channel),
                                    client.install_dir
                                ),
                                11.5,
                            )),
                    )
                    .child(check_button)
                    .into_element(),
            );
            if let Some(outcome) = result {
                children.push(update_result_view(ctx, client, outcome).into_element());
            }
        }
    }
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(14.0))
        .children(children)
}

fn channel_selector(ctx: &UiCtx, current: &str) -> View {
    let ctx_stable = ctx.clone();
    let ctx_nightly = ctx.clone();
    segmented_control(
        204.0,
        vec![
            (
                "稳定版",
                current == "stable",
                Box::new(move || {
                    if ctx_stable.update_checking.get_untracked() {
                        ctx_stable.update_checking.set(false);
                        ctx_stable.pending_update_target.set(None);
                    }
                    ctx_stable.channel.set("stable".to_string());
                    ctx_stable.update_result.set(None);
                }),
            ),
            (
                "夜间构建",
                current == "nightly",
                Box::new(move || {
                    if ctx_nightly.update_checking.get_untracked() {
                        ctx_nightly.update_checking.set(false);
                        ctx_nightly.pending_update_target.set(None);
                    }
                    ctx_nightly.channel.set("nightly".to_string());
                    ctx_nightly.update_result.set(None);
                }),
            ),
        ],
    )
}

fn start_client_update_check(ctx: &UiCtx, client: &ClientInstallation, channel: &str) {
    if ctx.update_checking.get_untracked() {
        return;
    }
    let launcher = ctx.launcher.get_untracked();
    let settings = ctx.snapshot.get_untracked().settings;
    let request_id = ctx.client_update_seq.with(|seq| {
        *seq += 1;
        *seq
    });
    ctx.update_result.set(None);
    ctx.update_checking.set(true);
    ctx.pending_update_target
        .set(Some((client.id.clone(), channel.to_string())));
    ctx.request(BackendRequest::CheckClientUpdate {
        request_id,
        request: CheckClientUpdateRequest {
            client_id: client.client_id.clone(),
            client_installation_id: Some(client.id.clone()),
            channel: channel.to_string(),
            manifest_url: if launcher.manifest_url.trim().is_empty() {
                None
            } else {
                Some(launcher.manifest_url.trim().to_string())
            },
            platform: None,
            network_route: settings.network_route.clone(),
            use_manifest_source: launcher.use_manifest_source,
        },
    });
}

fn update_result_view(
    ctx: &UiCtx,
    client: &ClientInstallation,
    result: Result<ClientUpdateCheck, String>,
) -> View {
    match result {
        Err(error) => notice_box(format!("检查更新失败：{error}"), RED, RED_TINT, RED_LINE),
        Ok(check) => {
            let latest_text = if check.latest_version.is_empty() {
                "未知".to_string()
            } else {
                check.latest_version.clone()
            };
            let up_to_date = check.is_up_to_date();
            let badge_view = if check.needs_update {
                badge("需要更新", YELLOW, YELLOW_TINT)
            } else if up_to_date {
                badge("已是最新", GREEN, GREEN_TINT)
            } else if check.reason != UpdateCheckReason::None {
                badge("无法自动更新", YELLOW, YELLOW_TINT)
            } else {
                badge("可手动处理", TEXT_SOFT, PANEL_ALT)
            };
            let mut content: Vec<AnyElement> = Vec::new();
            content.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(t_section(format!("最新版本 {latest_text}")))
                    .child(badge(
                        source_label(check.source_kind.clone()),
                        TEXT_SOFT,
                        PANEL_ALT,
                    ))
                    .child(badge_view)
                    .into_element(),
            );
            if let Some(message) = &check.message {
                content.push(t_body(message.clone(), 12.0).into_element());
            }
            if check.action == UpdateAction::None && check.reason != UpdateCheckReason::None {
                content.push(
                    t_dim(
                        format!(
                            "无法自动更新：{}。可以按提示手动处理，或换一个渠道再试。",
                            reason_label(check.reason)
                        ),
                        11.5,
                    )
                    .into_element(),
                );
            }
            let mut buttons: Vec<AnyElement> = Vec::new();
            match check.action {
                UpdateAction::Download if check.needs_update => {
                    let official_source =
                        crate::official_releases::supports_official_version_history(
                            &client.client_id,
                        ) && matches!(
                            check.source_kind,
                            UpdateSourceKind::DdnetOfficial | UpdateSourceKind::GithubRelease
                        );
                    if official_source {
                        let ctx_install = ctx.clone();
                        let version = check.latest_version.clone();
                        buttons.push(if ctx.official_installing.get().is_some() {
                            btn_secondary_disabled(text("正在安装…")).into_element()
                        } else {
                            btn_primary(text("安装最新版本"), move || {
                                ctx_install.install_official_release_as_update(&version);
                            })
                            .into_element()
                        });
                        let size_text = if check.asset.size > 0 {
                            format!("安装包大小 {}", format_bytes(check.asset.size))
                        } else {
                            "安装包大小未知".to_string()
                        };
                        content.push(
                            t_dim(
                                format!(
                                    "{size_text} · 将安装到受管版本实例目录；若当前实例为默认实例，校验完成后自动切换为默认版本。"
                                ),
                                11.0,
                            )
                            .into_element(),
                        );
                    } else {
                        let ctx_download = ctx.clone();
                        let client_id = client.id.clone();
                        let channel = check.channel.clone();
                        buttons.push(if ctx.download_starting.get() {
                            btn_secondary_disabled(text("正在准备下载…")).into_element()
                        } else {
                            btn_primary(text("下载更新"), move || {
                                start_download_request(&ctx_download, &client_id, &channel);
                            })
                            .into_element()
                        });
                        content.push(
                            t_dim(
                                format!(
                                    "资产大小 {} · 下载完成后会校验 sha256，通过后再允许安装。",
                                    format_bytes(check.asset.size)
                                ),
                                11.0,
                            )
                            .into_element(),
                        );
                    }
                }
                UpdateAction::OpenUrl => {
                    if let Some(url) = check.action_url.clone() {
                        buttons.push(
                            btn_secondary(text("打开下载页"), move || {
                                drop(open_url(url.clone()));
                            })
                            .into_element(),
                        );
                    }
                }
                UpdateAction::None if up_to_date => {
                    content.push(
                        notice_box(
                            "当前已是最新版本，不需要更新。".to_string(),
                            GREEN,
                            GREEN_TINT,
                            GREEN_LINE,
                        )
                        .into_element(),
                    );
                }
                _ => {}
            }
            if !buttons.is_empty() {
                content.push(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .w_full()
                        .children(buttons)
                        .into_element(),
                );
            }
            panel()
                .w_full()
                .bg(TINT_07)
                .p(px(16.0))
                .gap_3()
                .children(content)
        }
    }
}

fn start_download_request(ctx: &UiCtx, client_installation_id: &str, channel: &str) {
    if ctx.download_starting.get_untracked() {
        return;
    }
    if ctx.download.get_untracked().is_some_and(|job| {
        matches!(
            job.status,
            DownloadJobStatus::Pending
                | DownloadJobStatus::Downloading
                | DownloadJobStatus::Installing
        )
    }) {
        ctx.notify(
            super::state::ToastTone::Info,
            "已有下载或安装任务进行中，请等待当前任务结束。".to_string(),
        );
        return;
    }
    let launcher = ctx.launcher.get_untracked();
    let settings = ctx.snapshot.get_untracked().settings;
    ctx.download_starting.set(true);
    ctx.download.set(None);
    ctx.request(BackendRequest::StartUpdateDownload {
        request: StartUpdateDownloadRequest {
            client_installation_id: client_installation_id.to_string(),
            channel: channel.to_string(),
            manifest_url: if launcher.manifest_url.trim().is_empty() {
                None
            } else {
                Some(launcher.manifest_url.trim().to_string())
            },
            platform: None,
            network_route: settings.network_route.clone(),
            use_manifest_source: launcher.use_manifest_source,
        },
    });
}

fn download_panel(ctx: &UiCtx, snapshot: &AppSnapshot, client_id: Option<&str>) -> View {
    let active = ctx.download.get();
    let active_id = active.as_ref().map(|job| job.id.clone());
    let recoveries: Vec<&DownloadJobRecovery> = snapshot
        .recoveries
        .iter()
        .filter(|recovery| {
            Some(&recovery.job.id) != active_id.as_ref()
                && client_id.is_some_and(|id| recovery.job.client_installation_id == id)
                && (recovery.can_install || recovery.can_retry)
        })
        .collect();
    let active_recovery = active_id.as_ref().and_then(|job_id| {
        snapshot
            .recoveries
            .iter()
            .find(|recovery| recovery.job.id == *job_id)
    });
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(t_section("下载与安装").into_element());
    match active {
        Some(job) => children.push(download_job_card(ctx, &job, active_recovery).into_element()),
        None => children.push(
            t_dim(
                "当前没有活动下载任务。检查到新版本后，点击「下载更新」开始。",
                12.0,
            )
            .into_element(),
        ),
    }
    if !recoveries.is_empty() {
        children.push(t_section("可恢复任务").into_element());
        for recovery in recoveries {
            children.push(recovery_row(ctx, recovery).into_element());
        }
    }
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(12.0))
        .children(children)
}

fn download_job_card(
    ctx: &UiCtx,
    job: &DownloadJob,
    recovery: Option<&DownloadJobRecovery>,
) -> View {
    let mut children: Vec<AnyElement> = Vec::new();
    let verify_progress = ctx
        .verify_progress
        .get()
        .filter(|(client_id, _, _)| *client_id == job.client_installation_id);
    children.push(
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
                    .flex_col()
                    .gap_1()
                    .child(
                        t_body(format!("{} · v{}", job.client_id, job.version), 14.0)
                            .text_color(TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(t_dim(
                        format!("渠道 {} · 任务 {}", job.channel, job.id),
                        11.0,
                    )),
            )
            .child(job_status_badge(&job.status))
            .into_element(),
    );
    children.push(status_steps(&job.status).into_element());
    match job.status {
        DownloadJobStatus::Pending | DownloadJobStatus::Downloading => {
            let fraction = if job.size > 0 {
                (job.downloaded_bytes as f32 / job.size as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let value = fraction;
            let ctx_cancel = ctx.clone();
            let job_id = job.id.clone();
            children.push(
                view()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_full()
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .child(t_body(
                                if job.status == DownloadJobStatus::Pending {
                                    "正在准备下载…".to_string()
                                } else {
                                    "正在下载安装包…".to_string()
                                },
                                12.0,
                            ))
                            .child(
                                text(format!("{:.0}%", fraction * 100.0))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.0))
                                    .text_color(ACCENT),
                            ),
                    )
                    .child(progress_bar(move || value, ACCENT, 7.0))
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .child(t_dim(
                                format!(
                                    "{} / {}",
                                    format_bytes(job.downloaded_bytes),
                                    format_bytes(job.size)
                                ),
                                11.0,
                            ))
                            .child(if verify_progress.is_some() {
                                t_dim("正在校验，暂时无法取消", 11.0).into_element()
                            } else {
                                btn_quiet(text("取消下载"), move || {
                                    ctx_cancel.request(BackendRequest::CancelDownload {
                                        job_id: job_id.clone(),
                                    });
                                })
                                .into_element()
                            }),
                    )
                    .into_element(),
            );
            if let Some((_, bytes_read, total)) = verify_progress {
                let verified_bytes = bytes_read;
                let verify_total = total;
                let verify_fraction = if verify_total > 0 {
                    (verified_bytes as f32 / verify_total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                children.push(
                    view()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w_full()
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .w_full()
                                .child(t_body("正在校验安装包 sha256…", 12.0).text_color(ACCENT))
                                .child(
                                    text(format!("{:.0}%", verify_fraction * 100.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(13.0))
                                        .text_color(ACCENT),
                                ),
                        )
                        .child(progress_bar(move || verify_fraction, ACCENT, 4.0))
                        .into_element(),
                );
            }
        }
        DownloadJobStatus::Verified => {
            let ctx_install = ctx.clone();
            let job_id = job.id.clone();
            children.push(
                notice_box(
                    "下载完成并通过 size 与 sha256 校验，可以安装。".to_string(),
                    GREEN,
                    GREEN_TINT,
                    GREEN_LINE,
                )
                .into_element(),
            );
            children.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(btn_primary(text("安装更新"), move || {
                        ctx_install.request_install_update(&job_id);
                    }))
                    .into_element(),
            );
        }
        DownloadJobStatus::Installing => {
            children.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(view().w(px(8.0)).h(px(8.0)).rounded_full().bg(ACCENT))
                    .child(t_body("正在安装更新，请保持客户端关闭…", 12.0))
                    .into_element(),
            );
        }
        DownloadJobStatus::Completed => {
            children.push(
                notice_box(
                    format!(
                        "更新 v{} 已安装完成。现在可以在启动台启动客户端。",
                        job.version
                    ),
                    GREEN,
                    GREEN_TINT,
                    GREEN_LINE,
                )
                .into_element(),
            );
        }
        DownloadJobStatus::Canceled => {
            let ctx_retry = ctx.clone();
            let target = job.client_installation_id.clone();
            let channel = job.channel.clone();
            children.push(
                notice_box(
                    "下载已取消，临时文件已清理。".to_string(),
                    YELLOW,
                    YELLOW_TINT,
                    YELLOW_LINE,
                )
                .into_element(),
            );
            children.push(
                btn_secondary(text("重新下载"), move || {
                    start_download_request(&ctx_retry, &target, &channel);
                })
                .into_element(),
            );
        }
        DownloadJobStatus::Failed => {
            let ctx_retry = ctx.clone();
            let target = job.client_installation_id.clone();
            let channel = job.channel.clone();
            let can_install_cached = recovery.is_some_and(|item| item.can_install);
            let can_retry = recovery.is_none_or(|item| item.can_retry);
            children.push(
                notice_box(
                    format!(
                        "下载或安装失败：{}",
                        job.error.as_deref().unwrap_or("未知错误")
                    ),
                    RED,
                    RED_TINT,
                    RED_LINE,
                )
                .into_element(),
            );
            let mut actions: Vec<AnyElement> = Vec::new();
            if can_install_cached {
                let ctx_install = ctx.clone();
                let job_for_install = job.clone();
                actions.push(
                    btn_primary(text("使用缓存重试安装"), move || {
                        ctx_install.request_install_recovery(&job_for_install);
                    })
                    .into_element(),
                );
            }
            if can_retry {
                actions.push(
                    btn_secondary(text("重新下载"), move || {
                        start_download_request(&ctx_retry, &target, &channel);
                    })
                    .into_element(),
                );
            }
            children.push(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .children(actions)
                    .into_element(),
            );
        }
    }
    panel()
        .w_full()
        .bg(TINT_07)
        .p(px(16.0))
        .gap_3()
        .children(children)
}

fn recovery_row(ctx: &UiCtx, recovery: &DownloadJobRecovery) -> View {
    let job = &recovery.job;
    let ctx_install = ctx.clone();
    let ctx_retry = ctx.clone();
    let job_for_install = job.clone();
    let target = job.client_installation_id.clone();
    let channel = job.channel.clone();
    panel().w_full().bg(TINT_07).p(px(14.0)).gap_2().child(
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
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .child(
                        t_body(format!("{} · v{}", job.client_id, job.version), 12.5)
                            .text_color(TEXT),
                    )
                    .child(t_dim(recovery.user_message.clone(), 11.0))
                    .child(t_dim(
                        format!(
                            "缓存状态：{} · 任务 {}",
                            cache_state_label(&recovery.cache_state),
                            job.id
                        ),
                        10.5,
                    )),
            )
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(if recovery.can_install {
                        btn_primary(text("安装缓存"), {
                            let ctx_install = ctx_install.clone();
                            let job_for_install = job_for_install.clone();
                            move || {
                                ctx_install.request_install_recovery(&job_for_install);
                            }
                        })
                        .into_element()
                    } else {
                        view().into_element()
                    })
                    .child(if recovery.can_retry {
                        btn_secondary(text("重新下载"), {
                            let ctx_retry = ctx_retry.clone();
                            let target = target.clone();
                            let channel = channel.clone();
                            move || start_download_request(&ctx_retry, &target, &channel)
                        })
                        .into_element()
                    } else {
                        view().into_element()
                    }),
            ),
    )
}

fn history_panel(
    ctx: &UiCtx,
    snapshot: &AppSnapshot,
    selected: Option<&ClientInstallation>,
) -> View {
    let mut children: Vec<AnyElement> = Vec::new();
    children.push(t_section("安装历史").into_element());
    let official_family = selected.is_some_and(|client| {
        crate::official_releases::supports_official_version_history(&client.client_id)
    });
    let records: Vec<&InstallHistoryRecord> = snapshot
        .history
        .iter()
        .filter(|record| match selected {
            Some(client) if official_family => {
                crate::client_catalog::normalize_client_id(&record.client_id)
                    == crate::client_catalog::normalize_client_id(&client.client_id)
            }
            Some(client) => record.client_installation_id == client.id,
            None => false,
        })
        .take(8)
        .collect();
    if records.is_empty() {
        children.push(
            t_dim(
                "所选客户端还没有安装历史。成功安装后会在关闭窗口前保留回滚记录。",
                12.0,
            )
            .into_element(),
        );
    } else {
        for record in records {
            children.push(history_row(ctx, record).into_element());
        }
    }
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(12.0))
        .children(children)
}

fn history_row(ctx: &UiCtx, record: &InstallHistoryRecord) -> View {
    let ctx_rollback = ctx.clone();
    let ctx_switch = ctx.clone();
    let snapshot = ctx.snapshot.get_untracked();
    let target_client = snapshot
        .clients
        .iter()
        .find(|client| client.id == record.client_installation_id)
        .cloned();
    let can_rollback = record.status == InstallHistoryStatus::Completed
        && target_client.is_some()
        && record
            .rollback_path
            .as_deref()
            .is_some_and(|path| std::path::Path::new(path).exists());
    let switch_target = target_client
        .as_ref()
        .filter(|client| {
            record.status == InstallHistoryStatus::Completed
                && client.version.as_deref() == Some(record.version.as_str())
                && !client.is_default
                && client.health == crate::models::ClientHealth::Ok
                && client.compatibility.can_launch
        })
        .map(|client| client.id.clone());
    panel()
        .w_full()
        .bg(TINT_07)
        .p(px(12.0))
        .gap_2()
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
                        .child(t_mono(format!("v{}", record.version), 12.0).text_color(TEXT))
                        .child(t_dim(record.client_id.clone(), 11.0))
                        .child(t_dim(
                            record
                                .completed_at
                                .clone()
                                .unwrap_or_else(|| "时间未知".to_string()),
                            10.5,
                        )),
                )
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(history_status_badge(&record.status))
                        .child(if can_rollback {
                            let ctx_rollback = ctx_rollback.clone();
                            let target = record.clone();
                            btn_quiet(text("回滚"), move || {
                                ctx_rollback.confirm_rollback.set(Some(target.clone()));
                            })
                            .into_element()
                        } else if let Some(target_id) = switch_target {
                            let selected_same = ctx_switch
                                .updates_selected_client
                                .get_untracked()
                                .as_deref()
                                == Some(target_id.as_str());
                            let switch_label = if selected_same {
                                "设为默认"
                            } else {
                                "切回此版本"
                            };
                            btn_quiet(text(switch_label), move || {
                                ctx_switch.request(BackendRequest::SetDefaultClient {
                                    id: target_id.clone(),
                                });
                            })
                            .into_element()
                        } else {
                            view().into_element()
                        }),
                ),
        )
        .child(if let Some(error) = &record.error {
            t_body(format!("错误：{error}"), 11.0)
                .text_color(RED)
                .into_element()
        } else {
            view().into_element()
        })
}

fn status_steps(status: &DownloadJobStatus) -> View {
    let steps = ["下载", "校验", "安装", "完成"];
    let current = match status {
        DownloadJobStatus::Pending | DownloadJobStatus::Downloading => 0,
        DownloadJobStatus::Verified | DownloadJobStatus::Installing => 2,
        DownloadJobStatus::Completed => 3,
        DownloadJobStatus::Canceled | DownloadJobStatus::Failed => 0,
    };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .children(steps.iter().enumerate().map(|(index, label)| {
            let done = index < current || *status == DownloadJobStatus::Completed;
            let active = index == current && *status != DownloadJobStatus::Completed;
            let color = if done {
                GREEN
            } else if active {
                ACCENT
            } else {
                MUTED
            };
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(view().w(px(7.0)).h(px(7.0)).rounded_full().bg(color))
                .child(
                    text(*label)
                        .font_family(FONT_BODY)
                        .text_size(px(11.0))
                        .text_color(color),
                )
                .into_element()
        }))
}

fn job_status_badge(status: &DownloadJobStatus) -> View {
    match status {
        DownloadJobStatus::Completed => badge("已完成", GREEN, GREEN_TINT),
        DownloadJobStatus::Verified => badge("已校验", GREEN, GREEN_TINT),
        DownloadJobStatus::Failed => badge("失败", RED, RED_TINT),
        DownloadJobStatus::Canceled => badge("已取消", YELLOW, YELLOW_TINT),
        DownloadJobStatus::Installing => badge("安装中", ACCENT, ACCENT_TINT),
        DownloadJobStatus::Downloading => badge("下载中", ACCENT, ACCENT_TINT),
        DownloadJobStatus::Pending => badge("等待中", MUTED, PANEL_ALT),
    }
}

fn notice_box(
    message: String,
    fg: AdaptiveColor,
    bg: AdaptiveColor,
    border: AdaptiveColor,
) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .rounded_lg()
        .bg(bg)
        .border(px(BORDER_WIDTH))
        .border_color(border)
        .child(t_body(message, 12.0).text_color(fg))
}

fn channel_label(channel: &str) -> &'static str {
    match channel {
        "nightly" => "夜间构建",
        _ => "稳定版",
    }
}

fn source_label(kind: UpdateSourceKind) -> &'static str {
    match kind {
        UpdateSourceKind::GithubRelease => "GitHub Release",
        UpdateSourceKind::Website => "官方网站",
        UpdateSourceKind::DdnetOfficial => "DDNet 官方",
        UpdateSourceKind::Manifest => "自维护 manifest",
        UpdateSourceKind::None => "无自动来源",
    }
}

fn reason_label(reason: UpdateCheckReason) -> &'static str {
    match reason {
        UpdateCheckReason::ClientNotInCatalog => "客户端不在内置目录",
        UpdateCheckReason::NoReleaseForChannel => "该渠道没有可用发布",
        UpdateCheckReason::NoAssetForPlatform => "没有匹配当前平台的资产",
        UpdateCheckReason::AutoUpdateDisabled => "该客户端未启用自动更新",
        UpdateCheckReason::ManifestEntryMissing => "manifest 中没有对应条目",
        UpdateCheckReason::None => "",
    }
}

fn cache_state_label(state: &DownloadCacheState) -> &'static str {
    match state {
        DownloadCacheState::Missing => "文件不存在",
        DownloadCacheState::Present => "文件存在但未校验",
        DownloadCacheState::Verified => "已校验",
        DownloadCacheState::Corrupted => "损坏",
    }
}
