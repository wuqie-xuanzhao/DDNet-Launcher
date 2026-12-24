//! 设置页面：外观、网络、启动行为、更新源、快捷方式与关于。

mod about;
mod appearance;
mod network;

use super::backend_bridge::BackendRequest;
use super::shell::PAGE_TOP_PADDING;
use super::state::{SettingsDraft, ToastTone, UiCtx, UiPhase};
use super::theme::*;
use crate::models::{ClientInstallation, NetworkRouteMode};
use crate::paths;
use crate::service::CreateShortcutsRequest;
use nsh_core::prelude::*;

/// 设置分组之间的垂直间距。
const SETTINGS_GROUP_GAP: f32 = 22.0;
/// 设置行左右内边距。
const SETTINGS_ROW_PADDING_X: f32 = 22.0;
/// 设置行上下内边距。
const SETTINGS_ROW_PADDING_Y: f32 = 16.0;
/// 行内单行输入框宽度。
const SETTINGS_INLINE_INPUT_WIDTH: f32 = 320.0;

/// 设置页面。
pub(crate) fn settings_page(ctx: &UiCtx) -> View {
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(22.0))
        .gap(px(18.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .w_full()
                        .min_h(px(42.0))
                        .child(t_title("设置", 28.0))
                        .child(settings_actions(ctx)),
                )
                .child(t_body(
                    "外观、网络、启动行为、更新源和玩家资料；修改后点击右上角「保存」生效。",
                    13.0,
                ))
                .child(t_dim(
                    "设置写入本地 SQLite；开机自启会同步到 Windows 注册表。",
                    11.5,
                )),
        )
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap(px(SETTINGS_GROUP_GAP))
                        .w_full()
                        .pb(px(12.0))
                        .child(appearance::appearance_section(ctx))
                        .child(network::network_section(ctx))
                        .child(launch_section(ctx))
                        .child(update_source_section(ctx))
                        .child(client_shortcut_section(ctx))
                        .child(profile_section(ctx))
                        .child(about::about_section(ctx)),
                ),
        )
}

/// 设置页右上角的未保存操作区：仅在草稿与已保存设置不同时显示。
fn settings_actions(ctx: &UiCtx) -> View {
    let ctx_actions = ctx.clone();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_shrink_0()
        .child(dynamic(move || -> Vec<AnyElement> {
            if !ctx_actions.settings_dirty.get() {
                return Vec::new();
            }
            if ctx_actions.settings_saving.get() {
                return vec![btn_primary_disabled(text("保存中…")).into_element()];
            }
            let ctx_cancel = ctx_actions.clone();
            let ctx_save = ctx_actions.clone();
            vec![
                btn_secondary(text("取消"), move || cancel_settings(&ctx_cancel)).into_element(),
                btn_primary(text("保存"), move || save_settings(&ctx_save)).into_element(),
            ]
        }))
}

fn cancel_settings(ctx: &UiCtx) {
    if ctx.settings_saving.get_untracked() {
        return;
    }
    ctx.settings_draft.set(saved_draft(ctx));
    ctx.settings_dirty.set(false);
    ctx.notify(ToastTone::Info, "已取消未保存的修改。".to_string());
}

/// 根据已保存的设置与启动器状态构造当前基线草稿。
fn saved_draft(ctx: &UiCtx) -> SettingsDraft {
    SettingsDraft::from_parts(
        &ctx.snapshot.get_untracked().settings,
        &ctx.launcher.get_untracked(),
    )
}

/// 草稿与已保存设置是否存在有效差异。
fn drafts_differ(draft: &SettingsDraft, saved: &SettingsDraft) -> bool {
    let mut comparable = draft.clone();
    if comparable.route_mode != NetworkRouteMode::LocalProxy {
        comparable.proxy_url = saved.proxy_url.clone();
    }
    comparable != *saved
}

/// 每次编辑草稿后重新计算未保存状态，改动回退到基线时自动隐藏保存入口。
fn refresh_dirty(ctx: &UiCtx) {
    let draft = ctx.settings_draft.get_untracked();
    let saved = saved_draft(ctx);
    ctx.settings_dirty.set(drafts_differ(&draft, &saved));
}

/// 响应式判定草稿字段是否与已保存设置不同。
fn draft_changed(
    ctx: &UiCtx,
    changed: impl Fn(&SettingsDraft, &SettingsDraft) -> bool + 'static,
) -> impl Fn() -> bool + 'static {
    let ctx = ctx.clone();
    move || {
        if !ctx.settings_dirty.get() {
            return false;
        }
        let draft = ctx.settings_draft.get();
        let saved = SettingsDraft::from_parts(&ctx.snapshot.get().settings, &ctx.launcher.get());
        changed(&draft, &saved)
    }
}

/// 响应式判定草稿字段是否与已保存设置不同（按字段读取器比较）。
fn field_dirty<T: PartialEq + 'static>(
    ctx: &UiCtx,
    getter: fn(&SettingsDraft) -> T,
) -> impl Fn() -> bool + 'static {
    draft_changed(ctx, move |draft, saved| getter(draft) != getter(saved))
}

fn save_settings(ctx: &UiCtx) {
    if ctx.settings_saving.get_untracked() {
        return;
    }
    let draft = ctx.settings_draft.get_untracked();
    let base = ctx.snapshot.get_untracked().settings;
    let settings = match draft.apply_to_settings(&base) {
        Ok(settings) => settings,
        Err(message) => {
            ctx.notify(ToastTone::Error, message);
            return;
        }
    };
    let name = draft.player_name.trim().to_string();
    if name.chars().count() > 15 {
        ctx.notify(ToastTone::Error, "昵称不能超过 15 个字符。".to_string());
        return;
    }
    if name.chars().any(char::is_control) {
        ctx.notify(ToastTone::Error, "昵称不能包含控制字符。".to_string());
        return;
    }
    // 等待后端 SettingsSaved 成功后再清除 dirty 并写入 launcher 状态，避免失败时误报已保存。
    ctx.settings_saving.set(true);
    ctx.request(BackendRequest::SaveSettings { settings });
}

/// 设置分组标题（位于卡片外上方的小号弱化文字）。
fn t_group(title: &'static str) -> Text {
    text(title)
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(12.5))
        .text_color(MUTED)
}

/// 行间细分隔线，左右与行内文字对齐。
fn setting_divider() -> View {
    view()
        .w_full()
        .px(px(SETTINGS_ROW_PADDING_X))
        .child(view().w_full().h(px(1.0)).bg(BORDER))
}

/// 设置行左侧的标签与说明。
fn setting_label(label: &'static str, hint: &'static str) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            t_body(label, 14.0)
                .text_color(TEXT)
                .font_weight(FontWeight::MEDIUM),
        )
        .child(t_dim(hint, 11.5))
}

/// 设置行左侧的标签与说明；`dirty` 为真时在标题右侧显示青色圆点。
fn setting_label_marked(
    label: &'static str,
    hint: &'static str,
    dirty: impl Fn() -> bool + 'static,
) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .child(
                    t_body(label, 14.0)
                        .text_color(TEXT)
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(dynamic(move || -> Vec<AnyElement> {
                    if dirty() {
                        vec![view()
                            .size(px(6.0))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(ACCENT)
                            .into_element()]
                    } else {
                        Vec::new()
                    }
                })),
        )
        .child(t_dim(hint, 11.5))
}

/// 左标签、右控件的设置行布局。
fn setting_row_layout(label: View, control: impl IntoElement) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap(px(24.0))
        .px(px(SETTINGS_ROW_PADDING_X))
        .py(px(SETTINGS_ROW_PADDING_Y))
        .child(view().flex_1().min_w(px(0.0)).child(label))
        .child(view().flex_shrink_0().child(control))
}

/// 左标签、右控件的设置行。
fn setting_row(label: &'static str, hint: &'static str, control: impl IntoElement) -> View {
    setting_row_layout(setting_label(label, hint), control)
}

/// 标签在上、控件铺满的设置行布局（多行输入、列表信息等）。
fn setting_stack_row_layout(label: View, control: impl IntoElement) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .px(px(SETTINGS_ROW_PADDING_X))
        .py(px(SETTINGS_ROW_PADDING_Y))
        .child(label)
        .child(control)
}

/// 标签在上、控件铺满的设置行（多行输入、列表信息等）。
fn setting_stack_row(label: &'static str, hint: &'static str, control: impl IntoElement) -> View {
    setting_stack_row_layout(setting_label(label, hint), control)
}

/// 设置分组：卡片外小标题 + 内部自动插入分隔线的行列表。
fn settings_group(title: &'static str, rows: Vec<View>) -> View {
    let mut card = panel().w_full();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card = card.child(setting_divider());
        }
        card = card.child(row);
    }
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(t_group(title))
        .child(card)
}

/// 卡片下方的补充说明。
fn setting_note(hint: &'static str) -> View {
    view().w_full().px(px(4.0)).child(t_dim(hint, 11.0))
}

/// 绑定到 `SettingsDraft` 布尔字段的开关行。
fn draft_toggle_row(
    ctx: &UiCtx,
    label: &'static str,
    hint: &'static str,
    getter: fn(&SettingsDraft) -> bool,
    setter: fn(&mut SettingsDraft, bool),
) -> View {
    let ctx_toggle = ctx.clone();
    view().w_full().child(dynamic(move || -> Vec<AnyElement> {
        let checked = getter(&ctx_toggle.settings_draft.get());
        let ctx_click = ctx_toggle.clone();
        let control = toggle_switch(checked, move || {
            let next = !getter(&ctx_click.settings_draft.get_untracked());
            update_draft(&ctx_click, |draft| setter(draft, next));
        });
        let dirty = field_dirty(&ctx_toggle, getter);
        vec![setting_row_layout(setting_label_marked(label, hint, dirty), control).into_element()]
    }))
}

/// 绑定到 `SettingsDraft` 字符串字段的单行输入框。
fn draft_input(
    ctx: &UiCtx,
    placeholder: &'static str,
    getter: fn(&SettingsDraft) -> String,
    setter: fn(&mut SettingsDraft, String),
) -> Input {
    let draft_value = ctx.settings_draft;
    let ctx_change = ctx.clone();
    text_input(
        move || draft_value.with(getter),
        placeholder,
        move |value| {
            ctx_change
                .settings_draft
                .update(|draft| setter(draft, value));
            refresh_dirty(&ctx_change);
        },
    )
}

/// 绑定到 `SettingsDraft` 字符串字段的多行输入框。
fn draft_area(
    ctx: &UiCtx,
    placeholder: &'static str,
    height: f32,
    getter: fn(&SettingsDraft) -> String,
    setter: fn(&mut SettingsDraft, String),
) -> Input {
    let draft_value = ctx.settings_draft;
    let ctx_change = ctx.clone();
    text_area(
        move || draft_value.with(getter),
        placeholder,
        height,
        move |value| {
            ctx_change
                .settings_draft
                .update(|draft| setter(draft, value));
            refresh_dirty(&ctx_change);
        },
    )
}

/// 关闭主窗口行为的分段选择器。
fn close_behavior_selector(ctx: &UiCtx) -> AnyElement {
    let ctx_close_mode = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let behavior = ctx_close_mode
            .settings_draft
            .get()
            .close_behavior
            .to_ascii_lowercase();
        let ctx_ask = ctx_close_mode.clone();
        let ctx_exit = ctx_close_mode.clone();
        let ctx_min = ctx_close_mode.clone();
        vec![segmented_control(
            360.0,
            vec![
                (
                    "每次询问",
                    behavior == "ask",
                    Box::new(move || {
                        update_draft(&ctx_ask, |draft| {
                            draft.close_behavior = "ask".to_string();
                        })
                    }),
                ),
                (
                    "直接退出",
                    behavior == "exit",
                    Box::new(move || {
                        update_draft(&ctx_exit, |draft| {
                            draft.close_behavior = "exit".to_string();
                        })
                    }),
                ),
                (
                    "最小化到托盘",
                    behavior == "minimize_to_tray" || behavior == "minimize",
                    Box::new(move || {
                        update_draft(&ctx_min, |draft| {
                            draft.close_behavior = "minimize_to_tray".to_string();
                        })
                    }),
                ),
            ],
        )
        .into_element()]
    })
    .into_element()
}

fn launch_section(ctx: &UiCtx) -> View {
    let rows = vec![
        setting_row_layout(
            setting_label_marked(
                "关闭主窗口时",
                "「最小化到托盘」会隐藏主窗口并只保留系统托盘图标；首次引导阶段会直接退出并保留当前引导进度。",
                draft_changed(ctx, |draft, saved| {
                    draft.close_behavior != saved.close_behavior
                }),
            ),
            close_behavior_selector(ctx),
        ),
        draft_toggle_row(
            ctx,
            "启动客户端后最小化启动器",
            "适合在游戏启动后把桌面让出来；游戏退出且下方选项开启时会自动恢复窗口。",
            |draft| draft.close_panel_after_launch,
            |draft, value| draft.close_panel_after_launch = value,
        ),
        draft_toggle_row(
            ctx,
            "退出游戏后显示启动器",
            "检测到被启动的客户端进程退出后，将最小化的启动器恢复并前置。",
            |draft| draft.exit_game_show_launcher,
            |draft, value| draft.exit_game_show_launcher = value,
        ),
        draft_toggle_row(
            ctx,
            "启动后自动检查更新",
            "进入主界面后自动检查默认客户端是否有新版本；首次引导阶段不触发。",
            |draft| draft.auto_check_updates,
            |draft, value| draft.auto_check_updates = value,
        ),
        draft_toggle_row(
            ctx,
            "开机自动启动",
            "写入当前用户的启动项（Windows 注册表 Run 键）。",
            |draft| draft.autostart,
            |draft, value| draft.autostart = value,
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("启动与关闭行为", rows))
        .child(setting_note("这些选项保存在本地设置中，保存后立即生效。"))
}

fn update_source_section(ctx: &UiCtx) -> View {
    let rows = vec![
        draft_toggle_row(
            ctx,
            "使用自维护 manifest 更新源",
            "默认按客户端内置来源检查更新；开启后检查更新与下载会强制读取 manifest。",
            |draft| draft.use_manifest_source,
            |draft, value| draft.use_manifest_source = value,
        ),
        setting_row_layout(
            setting_label_marked(
                "manifest 地址",
                "仅在上方开关开启时使用；必须为 HTTPS 地址。",
                draft_changed(ctx, |draft, saved| draft.manifest_url != saved.manifest_url),
            ),
            draft_input(
                ctx,
                "https://example.com/manifest.json",
                |draft| draft.manifest_url.clone(),
                |draft, value| draft.manifest_url = value,
            )
            .w(px(SETTINGS_INLINE_INPUT_WIDTH)),
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("高级更新源", rows))
        .child(setting_note(
            "给需要自定义更新清单的玩家使用；普通流程保持默认即可。",
        ))
}

/// 默认客户端所在磁盘的状态徽章。
fn disk_status_badges(ctx: &UiCtx) -> AnyElement {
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
                    .into_element()]
            }
            None => vec![t_dim(
                "点击「探测磁盘」查看默认客户端所在磁盘的可用空间与介质类型。",
                11.0,
            )
            .into_element()],
        }
    })
    .into_element()
}

fn client_shortcut_section(ctx: &UiCtx) -> View {
    let ctx_shortcuts = ctx.clone();
    let ctx_probe = ctx.clone();
    let default_client = ctx.snapshot.get().default_client;
    let default_info = match &default_client {
        Some(client) => format!(
            "{} {} · {}",
            client.display_name,
            client.version.as_deref().unwrap_or("版本未知"),
            client.install_dir
        ),
        None => "尚未设置默认客户端；快捷方式与磁盘探测会使用默认安装目录。".to_string(),
    };
    let target_for_probe = default_client
        .as_ref()
        .map(|client| client.install_dir.clone())
        .unwrap_or_else(|| {
            paths::default_ddnet_client_dir()
                .to_string_lossy()
                .replace('\\', "/")
        });
    let ctx_desktop = ctx_shortcuts.clone();
    let ctx_start_menu = ctx_shortcuts.clone();
    let client_desktop = default_client.clone();
    let client_start_menu = default_client.clone();
    let info = view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(t_mono(default_info, 12.0))
        .child(disk_status_badges(ctx))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(btn_secondary(text("探测磁盘"), move || {
                    ctx_probe.request(BackendRequest::ProbeDisk {
                        path: target_for_probe.clone(),
                    });
                }))
                .child(btn_secondary(text("创建桌面快捷方式"), move || {
                    create_shortcut_for_client(&ctx_desktop, client_desktop.as_ref(), true, false);
                }))
                .child(btn_secondary(
                    text("创建开始菜单快捷方式"),
                    move || {
                        create_shortcut_for_client(
                            &ctx_start_menu,
                            client_start_menu.as_ref(),
                            false,
                            true,
                        );
                    },
                )),
        );
    settings_group(
        "客户端目录与快捷方式",
        vec![setting_stack_row(
            "当前默认客户端",
            "快捷方式始终针对当前默认客户端创建；移除客户端记录不会删除磁盘目录。",
            info,
        )],
    )
}

fn create_shortcut_for_client(
    ctx: &UiCtx,
    client: Option<&ClientInstallation>,
    desktop: bool,
    start_menu: bool,
) {
    let Some(client) = client else {
        ctx.notify(
            ToastTone::Error,
            "还没有默认客户端，请先在「客户端管理」里设置默认客户端。".to_string(),
        );
        return;
    };
    ctx.request(BackendRequest::CreateShortcuts {
        request: CreateShortcutsRequest {
            executable_path: client.executable_path.clone(),
            working_dir: client.install_dir.clone(),
            display_name: client.display_name.clone(),
            desktop,
            start_menu,
        },
    });
}

fn profile_section(ctx: &UiCtx) -> View {
    let ctx_guide = ctx.clone();
    let rows = vec![
        setting_row_layout(
            setting_label_marked(
                "启动器昵称",
                "1–15 个字符，显示在启动台问候与告别页。",
                draft_changed(ctx, |draft, saved| draft.player_name != saved.player_name),
            ),
            draft_input(
                ctx,
                "例如：DDNet Player",
                |draft| draft.player_name.clone(),
                |draft, value| draft.player_name = value,
            )
            .max_length(15u32)
            .w(px(SETTINGS_INLINE_INPUT_WIDTH)),
        ),
        setting_row(
            "重新打开首次引导",
            "重新打开引导不会清除已登记的客户端，只会从头展示介绍、昵称、定位与导览。",
            btn_secondary(text("重新打开首次引导"), move || {
                let draft = ctx_guide.settings_draft.get_untracked();
                let name = draft.player_name.trim().to_string();
                ctx_guide.profile_name.set(name.clone());
                ctx_guide.update_launcher(|state| {
                    state.player_name = name;
                    state.use_manifest_source = draft.use_manifest_source;
                    state.manifest_url = draft.manifest_url.trim().to_string();
                    state.restart_onboarding();
                });
                ctx_guide.locate_tab.set(super::state::LocateTab::Download);
                ctx_guide.validate_result.set(None);
                ctx_guide.prepare.set(None);
                ctx_guide.prepare_target_touched.set(false);
                ctx_guide.phase.set(UiPhase::Onboarding);
                ctx_guide.go_to_page(super::state::Page::Home);
                let target = ctx_guide.prepare_target.get_untracked();
                ctx_guide.request(BackendRequest::ProbeDisk { path: target });
            }),
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("玩家昵称与首次引导", rows))
        .child(setting_note(
            "昵称只保存在本机启动器状态文件中；可以随时重新播放首次引导。",
        ))
}

fn update_draft(ctx: &UiCtx, update: impl FnOnce(&mut SettingsDraft)) {
    ctx.settings_draft.update(update);
    refresh_dirty(ctx);
}
