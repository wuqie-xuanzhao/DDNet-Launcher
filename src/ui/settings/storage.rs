//! 设置页「存储与备份」分区：数据目录、缓存、备份仓库与存储分析。

use super::{
    setting_label, setting_note, setting_row, setting_row_layout, setting_stack_row_layout,
    settings_group,
};
use crate::service::{BackupEntry, StorageOverview};
use crate::ui::icons::{icon, Icon};
use crate::ui::state::{StorageBusy, UiCtx};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「存储与备份」分区。
pub(super) fn storage_section(ctx: &UiCtx) -> View {
    let ctx_body = ctx.clone();
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(dynamic(move || -> Vec<AnyElement> {
            storage_body(&ctx_body)
        }))
}

/// 根据存储概览与加载状态组装整个分区内容。
fn storage_body(ctx: &UiCtx) -> Vec<AnyElement> {
    let busy = ctx.storage_busy.get();
    let mut items: Vec<AnyElement> = Vec::new();
    if let Some(error) = ctx.storage_error.get() {
        items.push(storage_error_notice(&error).into_element());
    }
    match ctx.storage.get() {
        Some(overview) => {
            items.push(data_directories_group(ctx, &overview, busy).into_element());
            items.push(backup_repository_group(ctx, &overview, busy).into_element());
            items.push(storage_analysis_group(ctx, &overview, busy).into_element());
            items.push(
                setting_note(
                    "恢复备份会覆盖当前客户端记录、应用设置、安装历史、游玩记录与启动器配置；不会删除磁盘上的客户端目录。",
                )
                .into_element(),
            );
        }
        None => items.push(storage_loading_card(ctx, busy).into_element()),
    }
    items
}

/// 页面内持久错误提示（加载失败或操作被拒绝时保留到下一次操作）。
fn storage_error_notice(error: &str) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(RED_TINT)
        .border(px(BORDER_WIDTH))
        .border_color(RED_LINE)
        .child(t_body(format!("存储操作失败：{error}"), 12.0).text_color(RED))
}

/// 尚未读取存储概览时的占位卡片与读取按钮。
fn storage_loading_card(ctx: &UiCtx, busy: Option<StorageBusy>) -> View {
    let ctx_load = ctx.clone();
    let loading = busy == Some(StorageBusy::Load);
    let button = if busy.is_some() {
        btn_secondary_disabled(text(if loading {
            "正在读取…"
        } else {
            "读取存储信息"
        }))
    } else {
        btn_secondary(text("读取存储信息"), move || ctx_load.load_storage())
    };
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(12.0))
        .child(t_section("存储信息"))
        .child(t_body(
            if loading {
                "正在读取数据目录、缓存与备份仓库信息…"
            } else {
                "尚未读取存储信息；点击下方按钮查看数据目录、缓存与备份仓库的实际占用。"
            },
            12.5,
        ))
        .child(view().flex().flex_row().child(button))
}

/// 「数据目录与缓存」分组。
fn data_directories_group(
    ctx: &UiCtx,
    overview: &StorageOverview,
    busy: Option<StorageBusy>,
) -> View {
    settings_group(
        "数据目录与缓存",
        vec![
            data_dir_row(overview),
            state_file_row(overview),
            cache_dir_row(ctx, overview, busy),
        ],
    )
}

fn data_dir_row(overview: &StorageOverview) -> View {
    let path = overview.data_dir.clone();
    let open = open_dir_button("打开数据目录", path.clone());
    let mode = badge(
        if overview.portable {
            "便携模式"
        } else {
            "标准模式"
        },
        TEXT_SOFT,
        PANEL_ALT,
    );
    setting_stack_row_layout(
        setting_label(
            "启动器数据目录",
            "保存 SQLite 数据库（客户端记录、设置、历史）与启动器状态配置；可执行文件旁存在 .portable 时启用便携模式。",
        ),
        view()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(path_box(path))
            .child(row_footer(mode, vec![open.into_element()])),
    )
}

fn state_file_row(overview: &StorageOverview) -> View {
    setting_stack_row_layout(
        setting_label(
            "启动器状态文件",
            "保存首次引导进度、昵称、浅深色主题与自定义备份位置。",
        ),
        view()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(path_box(overview.state_path.clone()))
            .child(row_footer(
                badge(
                    format!("占用 {}", format_bytes(overview.state_bytes)),
                    TEXT_SOFT,
                    PANEL_ALT,
                ),
                Vec::new(),
            )),
    )
}

fn cache_dir_row(ctx: &UiCtx, overview: &StorageOverview, busy: Option<StorageBusy>) -> View {
    let path = overview.cache_dir.clone();
    let open = open_dir_button("打开缓存目录", path.clone());
    let ctx_clear = ctx.clone();
    let clear = match busy {
        Some(StorageBusy::ClearCache) => btn_secondary_disabled(text("正在清理…")),
        Some(_) => btn_secondary_disabled(text("清理过期缓存")),
        None => btn_secondary(text("清理过期缓存"), move || {
            ctx_clear.clear_expired_cache();
        }),
    };
    setting_stack_row_layout(
        setting_label(
            "缓存目录",
            "保存安装包下载缓存、校验临时文件与解压 staging；超过 30 天未使用的下载缓存可手动清理。",
        ),
        view()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(path_box(path))
            .child(row_footer(
                badge(
                    format!("占用 {}", format_bytes(overview.cache_bytes)),
                    TEXT_SOFT,
                    PANEL_ALT,
                ),
                vec![clear.into_element(), open.into_element()],
            )),
    )
}

/// 「备份文件仓库」分组：位置、立即备份与已有备份列表。
fn backup_repository_group(
    ctx: &UiCtx,
    overview: &StorageOverview,
    busy: Option<StorageBusy>,
) -> View {
    let mut rows = vec![
        backup_location_row(ctx, overview, busy),
        backup_action_row(ctx, busy),
    ];
    if overview.backups.is_empty() {
        rows.push(setting_stack_row_layout(
            setting_label(
                "已有备份",
                "还没有备份。点击「立即备份」创建第一份包含数据库与启动器配置的备份。",
            ),
            view(),
        ));
    } else {
        for entry in &overview.backups {
            rows.push(backup_entry_row(ctx, entry, busy));
        }
    }
    settings_group("备份文件仓库", rows)
}

fn backup_location_row(ctx: &UiCtx, overview: &StorageOverview, busy: Option<StorageBusy>) -> View {
    let custom = ctx
        .launcher
        .get()
        .backup_dir
        .as_deref()
        .is_some_and(|dir| !dir.trim().is_empty());
    let path = overview.backup_dir.clone();
    let open = btn_quiet(text("打开备份文件夹"), move || {
        drop(open_path(path.clone()));
    });
    let ctx_change = ctx.clone();
    let change = match busy {
        Some(_) => btn_secondary_disabled(text("更改文件夹")),
        None => btn_secondary(text("更改文件夹"), move || {
            ctx_change.pick_backup_directory();
        }),
    };
    let mut buttons: Vec<AnyElement> = vec![change.into_element()];
    if custom {
        let ctx_reset = ctx.clone();
        buttons.push(match busy {
            Some(_) => btn_quiet_disabled(text("恢复默认位置")).into_element(),
            None => btn_quiet(text("恢复默认位置"), move || {
                ctx_reset.reset_backup_directory();
            })
            .into_element(),
        });
    }
    buttons.push(open.into_element());
    let location_badge = if custom {
        badge("自定义位置", ACCENT, ACCENT_TINT)
    } else {
        badge("默认位置", TEXT_SOFT, PANEL_ALT)
    };
    setting_stack_row_layout(
        setting_label(
            "备份位置",
            "备份以时间戳目录保存在此处；更改位置不会移动已有备份，请在新位置重新创建备份。",
        ),
        view()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(path_box(overview.backup_dir.clone()))
            .child(row_footer(location_badge, buttons)),
    )
}

fn backup_action_row(ctx: &UiCtx, busy: Option<StorageBusy>) -> View {
    let ctx_create = ctx.clone();
    let button = match busy {
        Some(StorageBusy::Backup) => btn_primary_disabled(text("正在备份…")),
        Some(_) => btn_primary_disabled(text("立即备份")),
        None => btn_primary(text("立即备份"), move || {
            ctx_create.create_backup();
        }),
    };
    setting_row_layout(
        setting_label(
            "立即备份当前数据",
            "将数据库一致快照（客户端记录、设置、安装历史、游玩记录）与启动器状态配置打包到备份位置；不包含客户端目录与下载缓存。",
        ),
        button,
    )
}

fn backup_entry_row(ctx: &UiCtx, entry: &BackupEntry, busy: Option<StorageBusy>) -> View {
    let ctx_restore = ctx.clone();
    let ctx_delete = ctx.clone();
    let restore_entry = entry.clone();
    let delete_entry = entry.clone();
    let label = view()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            t_body(
                format!("备份 {}", format_backup_time(&entry.created_at)),
                13.5,
            )
            .text_color(TEXT)
            .font_weight(FontWeight::MEDIUM),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    t_dim(
                        format!("目录：{} · {}", entry.id, format_bytes(entry.size_bytes)),
                        10.5,
                    )
                    .number_of_lines(1u32)
                    .truncate()
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(badge(
                    if entry.has_launcher_state {
                        "数据库 + 启动器配置"
                    } else {
                        "仅数据库"
                    },
                    TEXT_SOFT,
                    PANEL_ALT,
                )),
        );
    let restore = match busy {
        Some(_) => btn_secondary_disabled(text("恢复")),
        None => btn_secondary(text("恢复"), move || {
            ctx_restore
                .confirm_restore_backup
                .set(Some(restore_entry.clone()));
        }),
    };
    let delete = match busy {
        Some(_) => btn_quiet_disabled(text("删除")),
        None => btn_quiet(text("删除"), move || {
            ctx_delete
                .confirm_delete_backup
                .set(Some(delete_entry.clone()));
        }),
    };
    setting_row_layout(
        label,
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(restore)
            .child(delete),
    )
}

/// 「存储分析」分组：数据库、状态文件、缓存与备份占用汇总。
fn storage_analysis_group(
    ctx: &UiCtx,
    overview: &StorageOverview,
    busy: Option<StorageBusy>,
) -> View {
    let ctx_refresh = ctx.clone();
    let refresh = if busy.is_some() {
        btn_secondary_disabled(text("刷新占用"))
    } else {
        btn_secondary(text("刷新占用"), move || ctx_refresh.load_storage())
    };
    let backup_summary = view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(badge(
            format!("{} 份", overview.backup_count),
            TEXT_SOFT,
            PANEL_ALT,
        ))
        .child(badge(
            format_bytes(overview.backup_bytes),
            ACCENT,
            ACCENT_TINT,
        ));
    let rows = vec![
        setting_row(
            "SQLite 数据库",
            "包含客户端记录、应用设置、安装历史、游玩记录、下载任务与 WAL 日志。",
            badge(format_bytes(overview.database_bytes), TEXT_SOFT, PANEL_ALT),
        ),
        setting_row(
            "启动器状态文件",
            "保存首次引导进度、昵称、主题与自定义备份位置。",
            badge(format_bytes(overview.state_bytes), TEXT_SOFT, PANEL_ALT),
        ),
        setting_row(
            "下载缓存",
            "安装包缓存、校验临时文件与解压 staging。",
            badge(format_bytes(overview.cache_bytes), TEXT_SOFT, PANEL_ALT),
        ),
        setting_row_layout(
            setting_label("备份文件仓库", "备份仓库中的有效备份数量与占用总空间。"),
            backup_summary,
        ),
        setting_row(
            "重新统计",
            "重新扫描数据目录、缓存与备份仓库的实际占用。",
            refresh,
        ),
    ];
    settings_group("存储分析", rows)
}

/// 深色路径展示框。
fn path_box(path: String) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .h(px(42.0))
        .px(px(12.0))
        .rounded_xl()
        .bg(BG_DEEP)
        .border(px(BORDER_WIDTH))
        .border_color(BORDER_STRONG)
        .child(icon(Icon::Folder, 15.0, TEXT_SOFT))
        .child(
            t_mono(path, 11.5)
                .number_of_lines(1u32)
                .truncate()
                .flex_1()
                .min_w(px(0.0)),
        )
}

/// 路径框下方的一行：左侧状态徽章，右侧操作按钮。
fn row_footer(left: impl IntoElement, buttons: Vec<AnyElement>) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .child(view().flex().flex_row().items_center().gap_2().child(left))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .children(buttons),
        )
}

/// 使用系统默认方式打开文件夹的按钮。
fn open_dir_button(label: &'static str, path: String) -> ButtonElement {
    btn_secondary(text(label), move || {
        drop(open_path(path.clone()));
    })
}

/// 把 UTC RFC3339 时间转成紧凑的本地可读时间文本（保留 UTC 标注）。
fn format_backup_time(created_at: &str) -> String {
    let cleaned = created_at.trim().trim_end_matches('Z').replace('T', " ");
    let display: String = cleaned.chars().take(16).collect();
    if display.is_empty() {
        created_at.to_string()
    } else {
        format!("{display} UTC")
    }
}
