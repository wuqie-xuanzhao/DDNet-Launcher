//! 更新与下载页面共用的状态标签、步骤条与提示框。

use crate::models::{DownloadCacheState, DownloadJobStatus, UpdateCheckReason, UpdateSourceKind};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 下载/校验/安装进度步骤条。
pub(super) fn status_steps(status: &DownloadJobStatus) -> View {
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

/// 下载任务状态徽章。
pub(super) fn job_status_badge(status: &DownloadJobStatus) -> View {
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

/// 页面内提示框。
pub(super) fn notice_box(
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

/// 更新渠道显示名。
pub(super) fn channel_label(channel: &str) -> &'static str {
    match channel {
        "nightly" => "夜间构建",
        _ => "稳定版",
    }
}

/// 更新来源显示名。
pub(super) fn source_label(kind: UpdateSourceKind) -> &'static str {
    match kind {
        UpdateSourceKind::GithubRelease => "GitHub Release",
        UpdateSourceKind::Website => "官方网站",
        UpdateSourceKind::DdnetOfficial => "DDNet 官方",
        UpdateSourceKind::Manifest => "自维护 manifest",
        UpdateSourceKind::None => "无自动来源",
    }
}

/// 更新检查原因显示名。
pub(super) fn reason_label(reason: UpdateCheckReason) -> &'static str {
    match reason {
        UpdateCheckReason::ClientNotInCatalog => "客户端不在内置目录",
        UpdateCheckReason::NoReleaseForChannel => "该渠道没有可用发布",
        UpdateCheckReason::NoAssetForPlatform => "没有匹配当前平台的资产",
        UpdateCheckReason::AutoUpdateDisabled => "该客户端未启用自动更新",
        UpdateCheckReason::ManifestEntryMissing => "manifest 中没有对应条目",
        UpdateCheckReason::None => "",
    }
}

/// 下载缓存状态显示名。
pub(super) fn cache_state_label(state: &DownloadCacheState) -> &'static str {
    match state {
        DownloadCacheState::Missing => "文件不存在",
        DownloadCacheState::Present => "文件存在但未校验",
        DownloadCacheState::Verified => "已校验",
        DownloadCacheState::Corrupted => "损坏",
    }
}
