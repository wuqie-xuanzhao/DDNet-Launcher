//! 首次引导 Locate 页：下载最新 DDNet、使用已有目录或稍后再说。

use super::backend_bridge::BackendRequest;
use super::onboarding::{onboarding_frame, skip_onboarding, OnboardingHeader};
use super::state::{LocateTab, UiCtx};
use super::theme::*;
use crate::paths;
use crate::service::events::PrepareStage;
use nsh_core::prelude::*;

/// Locate 页完整视图。
pub(crate) fn locate_view(ctx: &UiCtx) -> View {
    let ctx_skip = ctx.clone();
    let ctx_back = ctx.clone();
    let body = view()
        .flex()
        .flex_col()
        .gap_4()
        .w_full()
        .child(tabs_row(ctx))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                match ctx.locate_tab.get() {
                    LocateTab::Download => vec![download_tab(&ctx).into_element()],
                    LocateTab::Existing => vec![existing_tab(&ctx).into_element()],
                    LocateTab::Later => vec![later_tab().into_element()],
                }
            }
        }));
    onboarding_frame(
        ctx,
        OnboardingHeader {
            progress: Some(2),
            title: "找到或准备好 DDNet",
            subtitle: "可以自动下载官方最新版，也可以直接使用电脑里已有的客户端。",
            badge_text: "",
        },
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
            .child(dynamic({
                let ctx = ctx.clone();
                move || -> Vec<AnyElement> { vec![primary_action(&ctx).into_element()] }
            })),
    )
}

/// 三个分页切换。
fn tabs_row(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let current = ctx.locate_tab.get();
        let ctx_download = ctx.clone();
        let ctx_existing = ctx.clone();
        let ctx_later = ctx.clone();
        vec![segmented_control(
            360.0,
            vec![
                (
                    "下载最新",
                    current == LocateTab::Download,
                    Box::new(move || {
                        ctx_download.locate_tab.set(LocateTab::Download);
                        let target = ctx_download.prepare_target.get_untracked();
                        ctx_download.request(BackendRequest::ProbeDisk { path: target });
                    }),
                ),
                (
                    "使用已有目录",
                    current == LocateTab::Existing,
                    Box::new(move || {
                        ctx_existing.locate_tab.set(LocateTab::Existing);
                        ctx_existing.validate_result.set(None);
                        ctx_existing.validating.set(false);
                    }),
                ),
                (
                    "稍后再说",
                    current == LocateTab::Later,
                    Box::new(move || {
                        ctx_later.locate_tab.set(LocateTab::Later);
                    }),
                ),
            ],
        )
        .into_element()]
    })
}

/// 下载最新版分页。
fn download_tab(ctx: &UiCtx) -> View {
    let ctx_input = ctx.clone();
    let default_dir = paths::default_ddnet_client_dir()
        .to_string_lossy()
        .replace('\\', "/");
    panel()
        .w_full()
        .p(px(24.0))
        .gap(px(16.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_body("安装目录", 12.5).text_color(TEXT))
                .child(t_dim(
                    "默认安装在用户数据目录，也可以填一个不存在的空目录；已有内容的目录不会被覆盖。",
                    11.5,
                )),
        )
        .child(directory_input_row(
            ctx,
            text_input(
                ctx.prepare_target,
                "例如 D:/Games/DDNet",
                move |value| {
                    ctx_input.prepare_target.set(value);
                    ctx_input.prepare_target_touched.set(true);
                },
            ),
            {
                let ctx = ctx.clone();
                move || ctx.prepare.get().is_some_and(|prepare| !prepare.done)
            },
            UiCtx::pick_prepare_directory,
        ))
        .child(
            text(format!("默认位置：{default_dir}"))
                .font_family(FONT_MONO)
                .text_size(px(10.5))
                .text_color(MUTED),
        )
        .child(disk_info_badges(ctx))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                prepare_status(&ctx)
            }
        }))
}

/// 安装目录输入框右侧的文件夹选择行。
fn directory_input_row(
    ctx: &UiCtx,
    input: impl IntoElement,
    disabled: impl Fn() -> bool + 'static,
    pick: fn(&UiCtx),
) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .child(view().flex_1().child(input))
        .child(directory_picker_button(ctx, disabled, pick))
}

/// 目录输入框右侧的文件夹选择按钮。
fn directory_picker_button(
    ctx: &UiCtx,
    disabled: impl Fn() -> bool + 'static,
    pick: fn(&UiCtx),
) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let ctx_pick = ctx.clone();
        vec![if ctx.picking_directory.get() {
            btn_secondary_disabled(text("选择中…")).into_element()
        } else if disabled() {
            btn_secondary_disabled(text("选择文件夹…")).into_element()
        } else {
            btn_secondary(text("选择文件夹…"), move || pick(&ctx_pick)).into_element()
        }]
    })
    .into_element()
}

/// 目标目录所在磁盘的可用空间、介质与挂载点徽章。
fn disk_info_badges(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        match ctx.disk_info.get() {
            Some(disk) => {
                let media = match disk.is_ssd {
                    Some(true) => "SSD",
                    Some(false) => "HDD",
                    None => "未知介质",
                };
                vec![view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(badge(
                        format!(
                            "可用 {} / 共 {}",
                            format_bytes(disk.free_bytes),
                            format_bytes(disk.total_bytes)
                        ),
                        TEXT_SOFT,
                        PANEL_ALT,
                    ))
                    .child(badge(media, ACCENT, ACCENT_TINT))
                    .child(badge(
                        format!("挂载点 {}", disk.mount_point),
                        MUTED,
                        PANEL_ALT,
                    ))
                    .into_element()]
            }
            None => vec![t_dim("正在探测目标目录所在磁盘…", 11.5).into_element()],
        }
    })
    .into_element()
}

/// 安装准备进度区。
fn prepare_status(ctx: &UiCtx) -> Vec<AnyElement> {
    let Some(prepare) = ctx.prepare.get() else {
        return vec![t_dim(
            "尚未开始安装。点击下方「安装 DDNet」下载官方最新版本并校验。",
            12.0,
        )
        .into_element()];
    };
    if prepare.done {
        return vec![prepare_done_notice(&prepare).into_element()];
    }
    vec![prepare_running_card(ctx, &prepare).into_element()]
}

fn prepare_done_notice(prepare: &super::state::PrepareUi) -> View {
    if let Some(error) = &prepare.error {
        return notice_box(
            format!("没有准备好 DDNet：{error}"),
            RED,
            RED_TINT,
            RED_LINE,
        );
    }
    if prepare.canceled {
        return notice_box(
            "已取消准备，临时文件与 staging 目录已清理。".to_string(),
            YELLOW,
            YELLOW_TINT,
            YELLOW_LINE,
        );
    }
    let detail = prepare
        .client
        .as_ref()
        .map(|client| {
            format!(
                "{} {} · {}",
                client.display_name,
                client.version.as_deref().unwrap_or("版本未知"),
                client.install_dir
            )
        })
        .unwrap_or_else(|| prepare.detail.clone());
    notice_box(
        format!("已就绪，进入主界面后就能启动。{detail}"),
        GREEN,
        GREEN_TINT,
        GREEN_LINE,
    )
}

fn prepare_running_card(ctx: &UiCtx, prepare: &super::state::PrepareUi) -> View {
    let ctx_cancel = ctx.clone();
    let progress = prepare.progress;
    let stage = prepare_stage_label(prepare.stage);
    panel()
        .bg(TINT_07)
        .p(px(18.0))
        .gap(px(12.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .child(t_section(format!("正在准备 DDNet · {stage}")))
                .child(
                    text(format_percent(progress))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.0))
                        .text_color(ACCENT),
                ),
        )
        .child(progress_bar(move || progress, ACCENT, 6.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .gap_3()
                .child(
                    t_dim(prepare.detail.clone(), 12.0)
                        .flex_1()
                        .number_of_lines(2u32),
                )
                .child(btn_quiet(text("取消安装"), move || {
                    ctx_cancel.cancel_prepare()
                })),
        )
}

/// 使用已有目录分页。
fn existing_tab(ctx: &UiCtx) -> View {
    let ctx_input = ctx.clone();
    panel()
        .w_full()
        .p(px(24.0))
        .gap(px(16.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_body("DDNet / Teeworlds 客户端目录", 12.5).text_color(TEXT))
                .child(t_dim(
                    "目录需要包含客户端可执行文件、storage.cfg 和 data 目录。校验通过后会作为已有实例加入客户端列表并设为默认。",
                    11.5,
                )),
        )
        .child(directory_input_row(
            ctx,
            text_input(
                ctx.locate_path,
                "例如 D:/Games/DDNet",
                move |value| {
                    if ctx_input.upsert_pending.get_untracked().is_some() {
                        return;
                    }
                    ctx_input.locate_path.set(value);
                    ctx_input.validate_result.set(None);
                    ctx_input.validating.set(false);
                },
            ),
            {
                let ctx = ctx.clone();
                move || ctx.validating.get() || ctx.upsert_pending.get().is_some()
            },
            UiCtx::pick_locate_directory,
        ))
        .child(validation_notice(ctx))
}

/// 已有目录校验中的进度与结果提示。
fn validation_notice(ctx: &UiCtx) -> AnyElement {
    let ctx = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        if ctx.validating.get() {
            return vec![t_dim("正在校验目录与客户端结构…", 12.0).into_element()];
        }
        match ctx.validate_result.get() {
            None => vec![],
            Some(Err(error)) => {
                vec![
                    notice_box(format!("目录校验未通过：{error}"), RED, RED_TINT, RED_LINE)
                        .into_element(),
                ]
            }
            Some(Ok(client)) => {
                let healthy = client.health == crate::models::ClientHealth::Ok;
                let launchable = healthy && client.compatibility.can_launch;
                let warning = if !healthy {
                    "目录结构不完整，不能保存为默认客户端。"
                } else if !launchable {
                    "客户端结构可用，但当前平台启动兼容性诊断未通过，可能无法启动。"
                } else {
                    "校验通过：目录结构与可执行文件就绪。"
                };
                let warning_color = if !healthy {
                    RED
                } else if !launchable {
                    YELLOW
                } else {
                    GREEN
                };
                let warning_bg = if !healthy {
                    RED_TINT
                } else if !launchable {
                    YELLOW_TINT
                } else {
                    GREEN_TINT
                };
                let warning_border = if !healthy {
                    RED_LINE
                } else if !launchable {
                    YELLOW_LINE
                } else {
                    GREEN_LINE
                };
                vec![notice_box(
                    format!(
                        "{warning} {} {} · {}",
                        client.display_name,
                        client.version.as_deref().unwrap_or("版本未知"),
                        client.install_dir
                    ),
                    warning_color,
                    warning_bg,
                    warning_border,
                )
                .into_element()]
            }
        }
    })
    .into_element()
}

/// 稍后再说分页。
fn later_tab() -> View {
    panel()
        .w_full()
        .p(px(24.0))
        .gap(px(16.0))
        .child(t_section("先进入主界面也可以"))
        .child(
            t_body(
                "之后可以在「客户端管理」里扫描本机客户端、手动添加客户端，或在「更新与下载」里检查更新。默认客户端配置完成后，启动台的启动按钮才会启用。",
                13.0,
            ),
        )
        .child(t_dim(
            "提示：随时可以在「设置 → 引导」里重新打开这套首次引导。",
            11.5,
        ))
}

/// 底部主操作按钮。
fn primary_action(ctx: &UiCtx) -> ButtonElement {
    let tab = ctx.locate_tab.get();
    match tab {
        LocateTab::Later => advance_button(ctx, "下一步"),
        LocateTab::Existing => {
            if ctx.upsert_pending.get().is_some() {
                return btn_primary_disabled(text("正在保存…"));
            }
            if ctx.validating.get() {
                return btn_secondary_disabled(text("校验中…"));
            }
            match ctx.validate_result.get() {
                Some(Ok(client))
                    if client.health == crate::models::ClientHealth::Ok
                        && client.compatibility.can_launch =>
                {
                    let ctx_use = ctx.clone();
                    btn_primary(text("使用这个目录，下一步"), move || {
                        ctx_use.save_locate_dir();
                    })
                }
                _ => {
                    let ctx_validate = ctx.clone();
                    btn_primary(text("校验目录"), move || {
                        ctx_validate.validate_locate_dir();
                    })
                }
            }
        }
        LocateTab::Download => match ctx.prepare.get() {
            Some(prepare) if !prepare.done => advance_button(ctx, "让它在后台安装，下一步"),
            Some(prepare) if prepare.done && prepare.error.is_none() && !prepare.canceled => {
                advance_button(ctx, "下一步")
            }
            Some(_) => {
                let ctx_prepare = ctx.clone();
                btn_primary(text("重试安装"), move || {
                    ctx_prepare.start_prepare();
                })
            }
            None => {
                let ctx_prepare = ctx.clone();
                btn_primary(text("安装 DDNet"), move || {
                    ctx_prepare.start_prepare();
                })
            }
        },
    }
}

/// 前进到导览页。
fn advance_button(ctx: &UiCtx, label: &'static str) -> ButtonElement {
    let ctx_next = ctx.clone();
    btn_primary(text(label), move || {
        ctx_next.update_launcher(|state| state.advance());
        ctx_next.enter_tour_page();
    })
}

/// 安装阶段中文标签。
fn prepare_stage_label(stage: PrepareStage) -> &'static str {
    match stage {
        PrepareStage::QueryRelease => "查询版本",
        PrepareStage::Download => "下载安装包",
        PrepareStage::Verify => "校验安装包",
        PrepareStage::Extract => "解压安装包",
        PrepareStage::Finalize => "写入配置",
        PrepareStage::Finished => "完成",
    }
}

/// 通用提示框。
fn notice_box(
    message: String,
    fg: AdaptiveColor,
    bg: AdaptiveColor,
    border: AdaptiveColor,
) -> View {
    view()
        .w_full()
        .p(px(14.0))
        .rounded_xl()
        .bg(bg)
        .border(px(BORDER_WIDTH))
        .border_color(border)
        .child(t_body(message, 12.5).text_color(fg))
}
