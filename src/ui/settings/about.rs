//! 设置页「关于」分区：版本、数据目录与启动器自更新检查。

use super::{setting_stack_row, settings_group};
use crate::paths;
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「关于」分区。
pub(super) fn about_section(ctx: &UiCtx) -> View {
    let checking = ctx.app_update_checking.get();
    let info = view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(about_identity())
        .child(about_actions(ctx, checking));
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(settings_group(
            "关于 DDNet Launcher",
            vec![setting_stack_row(
                "版本与许可",
                "纯 Rust 桌面启动器；本地管理客户端、更新下载与回滚。",
                info,
            )],
        ))
        .child(app_update_result(ctx))
}

fn about_identity() -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(logo_mark(36.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    t_body(
                        format!("DDNet Launcher v{}", env!("CARGO_PKG_VERSION")),
                        13.0,
                    )
                    .text_color(TEXT),
                )
                .child(t_mono(
                    format!(
                        "数据目录 {} · 缓存目录 {}",
                        paths::data_root().to_string_lossy().replace('\\', "/"),
                        paths::cache_root().to_string_lossy().replace('\\', "/")
                    ),
                    10.5,
                ))
                .child(t_dim(
                    "界面字体使用 MiSans（© 北京小米移动软件有限公司 / 汉仪字库）；许可证见 assets/fonts/MiSans-LICENSE.txt。",
                    10.5,
                )),
        )
}

fn about_actions(ctx: &UiCtx, checking: bool) -> View {
    let ctx_check = ctx.clone();
    let ctx_stats = ctx.clone();
    let ctx_diagnostics = ctx.clone();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(if checking {
            btn_secondary_disabled(text("正在检查…"))
        } else {
            btn_secondary(text("检查启动器更新"), move || {
                if ctx_check.app_update_checking.get_untracked() {
                    return;
                }
                ctx_check.app_update_checking.set(true);
                ctx_check.request(BackendRequest::CheckAppUpdate);
            })
        })
        .child(btn_secondary(text("导出游玩统计"), move || {
            ctx_stats.request(BackendRequest::ExportPlaytimeStats);
        }))
        .child(btn_secondary(text("导出诊断包"), move || {
            ctx_diagnostics.request(BackendRequest::ExportDiagnostics);
        }))
}

/// 启动器自更新检查结果（错误或更新详情卡片）。
fn app_update_result(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let busy = ctx.app_update_checking.get();
        match ctx.app_update.get() {
            None => vec![],
            Some(Err(error)) => vec![app_update_error(&error)],
            Some(Ok(update)) => vec![app_update_card(&ctx, &update, busy)],
        }
    })
    .into_element()
}

fn app_update_error(error: &str) -> AnyElement {
    view()
        .w_full()
        .p(px(14.0))
        .rounded_xl()
        .bg(RED_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(RED_LINE)
        .child(t_body(format!("启动器更新失败：{error}"), 12.0).text_color(RED))
        .into_element()
}

fn app_update_card(ctx: &UiCtx, update: &crate::ui::state::AppUpdateUi, busy: bool) -> AnyElement {
    let mut items: Vec<AnyElement> = vec![app_update_summary(update)];
    if let Some(asset_name) = update.asset_name.clone() {
        let size = update
            .expected_size
            .filter(|size| *size > 0)
            .map(format_asset_size)
            .unwrap_or_else(|| "未知大小".to_string());
        items.push(t_mono(format!("更新资产：{asset_name}（{size}）"), 11.0).into_element());
    }
    if let Some(error) = update.error.clone() {
        items.push(
            t_body(format!("上次失败：{error}"), 11.5)
                .text_color(RED)
                .into_element(),
        );
    }
    if let Some(notes) = update.release_notes.clone() {
        if !notes.trim().is_empty() {
            items.push(t_dim(notes, 11.0).number_of_lines(4u32).into_element());
        }
    }
    if let Some(actions) = app_update_actions(ctx, update, busy) {
        items.push(actions);
    }
    items.push(
        t_dim(
            "下载后校验 SHA-256；Windows 下安装器与便携版可执行文件还会校验 Authenticode 签名，签名失败拒绝应用。",
            11.0,
        )
        .into_element(),
    );
    panel()
        .w_full()
        .bg(TINT_07)
        .p(px(16.0))
        .gap_3()
        .children(items)
        .into_element()
}

fn app_update_summary(update: &crate::ui::state::AppUpdateUi) -> AnyElement {
    use crate::app_update::{AppUpdatePhase, LaunchInstallMode};
    let summary = if update.latest_version.trim().is_empty() {
        format!("当前 {}", update.current_version)
    } else {
        format!(
            "当前 {} · 最新 {}",
            update.current_version, update.latest_version
        )
    };
    let badge_view = match update.phase {
        AppUpdatePhase::Applying | AppUpdatePhase::RestartPending => {
            badge("正在应用", ACCENT, ACCENT_TINT)
        }
        AppUpdatePhase::Ready => badge("已下载", GREEN, GREEN_TINT),
        AppUpdatePhase::Failed => badge("更新失败", RED, RED_TINT),
        AppUpdatePhase::Downloading | AppUpdatePhase::Verifying => {
            badge("处理中", ACCENT, ACCENT_TINT)
        }
        _ if update.has_update => badge("有新版本", ACCENT, ACCENT_TINT),
        _ => badge("已是最新", GREEN, GREEN_TINT),
    };
    let mode_label = match update.install_mode {
        LaunchInstallMode::Portable => "便携版（替换 exe）",
        LaunchInstallMode::Installer => "安装版（静默安装器）",
    };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(t_body(summary, 12.5).text_color(TEXT))
        .child(badge_view.into_element())
        .child(badge(mode_label, TEXT_SOFT, PANEL_ALT).into_element())
        .into_element()
}

fn app_update_actions(
    ctx: &UiCtx,
    update: &crate::ui::state::AppUpdateUi,
    busy: bool,
) -> Option<AnyElement> {
    use crate::app_update::AppUpdatePhase;
    let mut actions: Vec<AnyElement> = Vec::new();
    match update.phase {
        AppUpdatePhase::Available if update.has_update => {
            let ctx_download = ctx.clone();
            actions.push(if busy {
                btn_secondary_disabled(text("正在处理…")).into_element()
            } else {
                btn_primary(text("下载并更新"), move || {
                    request_app_update(&ctx_download, BackendRequest::DownloadAppUpdate);
                })
                .into_element()
            });
        }
        AppUpdatePhase::Ready => {
            let ctx_apply = ctx.clone();
            actions.push(if busy {
                btn_secondary_disabled(text("正在处理…")).into_element()
            } else {
                btn_primary(text("安装并重启"), move || {
                    request_app_update(&ctx_apply, BackendRequest::ApplyAppUpdate);
                })
                .into_element()
            });
        }
        AppUpdatePhase::Downloading | AppUpdatePhase::Verifying => {
            actions.push(btn_secondary_disabled(text("正在下载并校验…")).into_element());
        }
        AppUpdatePhase::Applying | AppUpdatePhase::RestartPending => {
            actions.push(btn_secondary_disabled(text("正在应用更新…")).into_element());
        }
        _ => {}
    }
    if !update.release_url.trim().is_empty() {
        let url = update.release_url.clone();
        actions.push(
            btn_secondary(text("打开发布页"), move || {
                drop(open_url(url.clone()));
            })
            .into_element(),
        );
    }
    (!actions.is_empty()).then(|| {
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .children(actions)
            .into_element()
    })
}

fn request_app_update(ctx: &UiCtx, request: BackendRequest) {
    if ctx.app_update_checking.get_untracked() {
        return;
    }
    let applying = matches!(request, BackendRequest::ApplyAppUpdate);
    ctx.app_update_checking.set(true);
    if applying {
        ctx.app_update_apply_pending.set(true);
    }
    ctx.request(request);
}

/// 把字节数格式化为合适的显示单位。
fn format_asset_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
