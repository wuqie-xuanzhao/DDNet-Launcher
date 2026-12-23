//! 设置页面：外观、网络、扫描、启动行为、更新源、快捷方式与关于。

mod appearance;

use super::backend_bridge::BackendRequest;
use super::state::{SettingsDraft, ToastTone, UiCtx, UiPhase};
use super::theme::*;
use crate::models::{ClientInstallation, NetworkRouteMode};
use crate::paths;
use crate::service::CreateShortcutsRequest;
use nsh_core::prelude::*;

/// 设置页面。
pub(crate) fn settings_page(ctx: &UiCtx) -> View {
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(30.0))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_title("设置", 28.0))
                .child(t_body(
                    "调整界面外观、网络路由、扫描范围、启动行为和高级更新源；修改后点击底部「保存设置」生效。",
                    13.0,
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
                        .gap_4()
                        .w_full()
                        .pb(px(12.0))
                        .child(appearance::appearance_section(ctx))
                        .child(network_section(ctx))
                        .child(scan_section(ctx))
                        .child(launch_section(ctx))
                        .child(update_source_section(ctx))
                        .child(client_shortcut_section(ctx))
                        .child(profile_section(ctx))
                        .child(about_section(ctx)),
                ),
        )
        .child(settings_footer(ctx))
}

fn settings_footer(ctx: &UiCtx) -> View {
    let ctx_restore = ctx.clone();
    let ctx_dirty = ctx.clone();
    panel().w_full().bg(PANEL).p(px(12.0)).px(px(18.0)).child(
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
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .child(t_dim(
                        "设置写入本地 SQLite；开机自启会同步到 Windows 注册表。",
                        11.5,
                    ))
                    .child(dynamic(move || -> Vec<AnyElement> {
                        if ctx_dirty.settings_dirty.get() {
                            vec![badge("有未保存的修改", YELLOW, YELLOW_TINT).into_element()]
                        } else {
                            vec![]
                        }
                    })),
            )
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(btn_quiet(text("恢复已保存值"), move || {
                        if ctx_restore.settings_saving.get_untracked() {
                            return;
                        }
                        let snapshot = ctx_restore.snapshot.get_untracked();
                        let launcher = ctx_restore.launcher.get_untracked();
                        ctx_restore
                            .settings_draft
                            .set(SettingsDraft::from_parts(&snapshot.settings, &launcher));
                        ctx_restore.settings_dirty.set(false);
                        ctx_restore.notify(ToastTone::Info, "已恢复为上次保存的设置。".to_string());
                    }))
                    .child(dynamic({
                        let ctx_button = ctx.clone();
                        move || -> Vec<AnyElement> {
                            if ctx_button.settings_saving.get() {
                                return vec![btn_primary_disabled(text("保存中…")).into_element()];
                            }
                            let ctx_save = ctx_button.clone();
                            vec![btn_primary(text("保存设置"), move || {
                                save_settings(&ctx_save)
                            })
                            .into_element()]
                        }
                    })),
            ),
    )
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

fn settings_section(title: &'static str, hint: &'static str, body: impl IntoElement) -> View {
    panel()
        .w_full()
        .p(px(22.0))
        .gap(px(14.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_section(title))
                .child(t_dim(hint, 12.0)),
        )
        .child(body)
}

fn field_block(label: &'static str, hint: &'static str, control: impl IntoElement) -> View {
    view()
        .flex()
        .flex_col()
        .gap_2()
        .flex_1()
        .min_w(px(0.0))
        .child(t_body(label, 12.0).text_color(TEXT))
        .child(control)
        .child(t_dim(hint, 10.5))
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
            ctx_change.settings_dirty.set(true);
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
            ctx_change.settings_dirty.set(true);
        },
    )
}

fn network_route_selector(ctx: &UiCtx) -> AnyElement {
    let ctx_mode = ctx.clone();
    dynamic(move || -> Vec<AnyElement> {
        let mode = ctx_mode.settings_draft.get().route_mode;
        let ctx_direct = ctx_mode.clone();
        let ctx_auto = ctx_mode.clone();
        let ctx_proxy = ctx_mode.clone();
        vec![segmented_control(
            330.0,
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

fn network_section(ctx: &UiCtx) -> View {
    let mode_selector = network_route_selector(ctx);
    let proxy_branch = {
        let ctx = ctx.clone();
        when(
            move || ctx.settings_draft.get().route_mode == NetworkRouteMode::LocalProxy,
            move || {
                field_block(
                    "代理地址",
                    "支持 http://、https:// 代理地址，例如 http://127.0.0.1:7890。",
                    draft_input(
                        &ctx,
                        "http://127.0.0.1:7890",
                        |draft| draft.proxy_url.clone(),
                        |draft, value| draft.proxy_url = value,
                    ),
                )
            },
        )
    };
    let hosts = network_hosts_field(ctx);
    let mirrors = network_mirrors_field(ctx);
    settings_section(
        "网络与下载",
        "只影响启动器自己发起的 manifest、更新检查和安装包下载请求。",
        view()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(field_block(
                "网络路由",
                "直连最快；网络受限时可选择自动检测系统代理或本地代理。",
                mode_selector,
            ))
            .child(proxy_branch)
            .child(
                view()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .w_full()
                    .child(hosts)
                    .child(mirrors),
            ),
    )
}

fn network_hosts_field(ctx: &UiCtx) -> View {
    field_block(
        "额外信任的下载 host",
        "每行一个域名，仅作为基线白名单的补充；仍会拒绝私网地址和 IP 直连。",
        draft_area(
            ctx,
            "例如 ghproxy.example.com",
            72.0,
            |draft| draft.extra_trusted_hosts.clone(),
            |draft, value| draft.extra_trusted_hosts = value,
        ),
    )
}

fn network_mirrors_field(ctx: &UiCtx) -> View {
    field_block(
        "公共反代前缀",
        "每行一个前缀，留空时使用内置默认列表。下载时会并发竞速并自动回退。",
        draft_area(
            ctx,
            "例如 https://gh-proxy.example/",
            72.0,
            |draft| draft.mirror_prefixes.clone(),
            |draft, value| draft.mirror_prefixes = value,
        ),
    )
}

fn scan_section(ctx: &UiCtx) -> View {
    settings_section(
        "客户端扫描",
        "扫描只检查 Steam、各盘 Games 与用户 Downloads/Desktop/Documents 等常见位置，并对每个目录限制递归深度，不会扫描全盘。",
        view()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(field_block(
                "排除的目录",
                "每行一个绝对路径；这些目录及其子目录会被跳过。",
                draft_area(
                    ctx,
                    "例如 D:/Temp\nD:/Archive",
                    80.0,
                    |draft| draft.scan_excluded_paths.clone(),
                    |draft, value| draft.scan_excluded_paths = value,
                ),
            ))
            .child(
                view()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .w_full()
                    .child(field_block(
                        "最大结果数",
                        "留空使用默认值 50。",
                        draft_input(
                            ctx,
                            "50",
                            |draft| draft.scan_max_results.clone(),
                            |draft, value| draft.scan_max_results = value,
                        ),
                    ))
                    .child(field_block(
                        "扫描软超时（秒）",
                        "留空使用默认值 180。常见目录树较大时可调到 600 以上。",
                        draft_input(
                            ctx,
                            "180",
                            |draft| draft.scan_timeout_secs.clone(),
                            |draft, value| draft.scan_timeout_secs = value,
                        ),
                    )),
            ),
    )
}

fn launch_section(ctx: &UiCtx) -> View {
    let ctx_close_mode = ctx.clone();
    let close_mode_row = dynamic(move || -> Vec<AnyElement> {
        let behavior = ctx_close_mode
            .settings_draft
            .get()
            .close_behavior
            .to_ascii_lowercase();
        let ctx_ask = ctx_close_mode.clone();
        let ctx_exit = ctx_close_mode.clone();
        let ctx_min = ctx_close_mode.clone();
        vec![segmented_control(
            400.0,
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
    });
    let rows = view()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .child(field_block(
            "关闭主窗口时",
            "「最小化到托盘」会隐藏主窗口并只保留系统托盘图标；首次引导阶段会直接退出并保留当前引导进度。",
            close_mode_row,
        ))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                let checked = ctx.settings_draft.get().close_panel_after_launch;
                let ctx_toggle = ctx.clone();
                vec![toggle_row(
                    "启动客户端后最小化启动器",
                    "适合在游戏启动后把桌面让出来；游戏退出且下方选项开启时会自动恢复窗口。",
                    checked,
                    move || {
                        let next = !ctx_toggle
                            .settings_draft
                            .get_untracked()
                            .close_panel_after_launch;
                        update_draft(&ctx_toggle, |draft| {
                            draft.close_panel_after_launch = next;
                        });
                    },
                )
                .into_element()]
            }
        }))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                let checked = ctx.settings_draft.get().exit_game_show_launcher;
                let ctx_toggle = ctx.clone();
                vec![toggle_row(
                    "退出游戏后显示启动器",
                    "检测到被启动的客户端进程退出后，将最小化的启动器恢复并前置。",
                    checked,
                    move || {
                        let next = !ctx_toggle
                            .settings_draft
                            .get_untracked()
                            .exit_game_show_launcher;
                        update_draft(&ctx_toggle, |draft| {
                            draft.exit_game_show_launcher = next;
                        });
                    },
                )
                .into_element()]
            }
        }))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                let checked = ctx.settings_draft.get().auto_check_updates;
                let ctx_toggle = ctx.clone();
                vec![toggle_row(
                    "启动后自动检查更新",
                    "进入主界面后自动检查默认客户端是否有新版本；首次引导阶段不触发。",
                    checked,
                    move || {
                        let next = !ctx_toggle.settings_draft.get_untracked().auto_check_updates;
                        update_draft(&ctx_toggle, |draft| {
                            draft.auto_check_updates = next;
                        });
                    },
                )
                .into_element()]
            }
        }))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                let checked = ctx.settings_draft.get().autostart;
                let ctx_toggle = ctx.clone();
                vec![toggle_row(
                    "开机自动启动",
                    "写入当前用户的启动项（Windows 注册表 Run 键）。",
                    checked,
                    move || {
                        let next = !ctx_toggle.settings_draft.get_untracked().autostart;
                        update_draft(&ctx_toggle, |draft| draft.autostart = next);
                    },
                )
                .into_element()]
            }
        }));
    settings_section(
        "启动与关闭行为",
        "这些选项保存在本地设置中，保存后立即生效。",
        rows,
    )
}

fn update_source_section(ctx: &UiCtx) -> View {
    let manifest_toggle = dynamic({
        let ctx = ctx.clone();
        move || -> Vec<AnyElement> {
            let checked = ctx.settings_draft.get().use_manifest_source;
            let ctx_toggle = ctx.clone();
            vec![toggle_row(
                "使用自维护 manifest 更新源",
                "默认按客户端内置来源检查更新；开启后检查更新与下载会强制读取 manifest。",
                checked,
                move || {
                    let next = !ctx_toggle
                        .settings_draft
                        .get_untracked()
                        .use_manifest_source;
                    update_draft(&ctx_toggle, |draft| {
                        draft.use_manifest_source = next;
                    });
                },
            )
            .into_element()]
        }
    });
    let manifest_input = field_block(
        "manifest 地址",
        "仅在上方开关开启时使用；必须为 HTTPS 地址。",
        draft_input(
            ctx,
            "https://example.com/manifest.json",
            |draft| draft.manifest_url.clone(),
            |draft, value| draft.manifest_url = value,
        ),
    );
    settings_section(
        "高级更新源",
        "给需要自定义更新清单的玩家使用；普通流程保持默认即可。",
        view()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .child(manifest_toggle)
            .child(manifest_input),
    )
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
    settings_section(
        "客户端目录与快捷方式",
        "快捷方式始终针对当前默认客户端创建；移除客户端记录不会删除磁盘目录。",
        view()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(
                view()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w_full()
                    .child(t_body("当前默认客户端", 12.0).text_color(TEXT))
                    .child(t_mono(default_info, 11.5))
                    .child(dynamic({
                        let ctx = ctx.clone();
                        move || -> Vec<AnyElement> {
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
                                        .child(badge(media, CYAN, CYAN_TINT))
                                        .into_element()]
                                }
                                None => vec![t_dim(
                                    "点击「探测磁盘」查看默认客户端所在磁盘的可用空间与介质类型。",
                                    11.0,
                                )
                                .into_element()],
                            }
                        }
                    })),
            )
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
                        create_shortcut_for_client(
                            &ctx_desktop,
                            client_desktop.as_ref(),
                            true,
                            false,
                        );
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
            ),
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
    settings_section(
        "玩家昵称与首次引导",
        "昵称只保存在本机启动器状态文件中；可以随时重新播放首次引导。",
        view()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(field_block(
                "启动器昵称",
                "1–15 个字符，显示在启动台问候与告别页。",
                draft_input(
                    ctx,
                    "例如：DDNet Player",
                    |draft| draft.player_name.clone(),
                    |draft, value| draft.player_name = value,
                )
                .max_length(15u32),
            ))
            .child(
                view()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(btn_secondary(text("重新打开首次引导"), move || {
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
                    }))
                    .child(t_dim(
                        "重新打开引导不会清除已登记的客户端，只会从头展示介绍、昵称、定位与导览。",
                        11.0,
                    )),
            ),
    )
}

fn about_section(ctx: &UiCtx) -> View {
    let ctx_check = ctx.clone();
    let checking = ctx.app_update_checking.get();
    view()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .child(settings_section(
            "关于 DDNet Launcher",
            "纯 Rust 桌面启动器；本地管理客户端、更新下载与回滚。",
            view()
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .child(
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
                        ),
                )
                .child(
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
                        }),
                ),
        ))
        .child(dynamic({
            let ctx = ctx.clone();
            move || -> Vec<AnyElement> {
                match ctx.app_update.get() {
                    None => vec![],
                    Some(Err(error)) => vec![view()
                        .w_full()
                        .p(px(14.0))
                        .rounded_xl()
                        .bg(RED_TINT)
                        .border_1()
                        .border_color(rgba(0xff8a8055))
                        .child(t_body(format!("检查启动器更新失败：{error}"), 12.0).text_color(RED))
                        .into_element()],
                    Some(Ok(update)) => {
                        let mut items: Vec<AnyElement> = Vec::new();
                        items.push(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    t_body(
                                        format!(
                                            "当前 {} · 最新 {}",
                                            update.current_version, update.latest_version
                                        ),
                                        12.5,
                                    )
                                    .text_color(TEXT),
                                )
                                .child(if update.has_update {
                                    badge("有新版本", CYAN, CYAN_TINT).into_element()
                                } else {
                                    badge("已是最新", GREEN, GREEN_TINT).into_element()
                                })
                                .into_element(),
                        );
                        if let Some(notes) = update.release_notes.clone() {
                            if !notes.trim().is_empty() {
                                items.push(t_dim(notes, 11.0).number_of_lines(4u32).into_element());
                            }
                        }
                        if update.has_update {
                            let url = update.release_url.clone();
                            items.push(
                                view()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_3()
                                    .child(btn_primary(text("打开发布页"), move || {
                                        drop(open_url(url.clone()));
                                    }))
                                    .child(t_dim(
                                        "当前仅提示新版本，不会自动替换正在运行的启动器。",
                                        11.0,
                                    ))
                                    .into_element(),
                            );
                        }
                        vec![panel()
                            .w_full()
                            .bg(rgba(0xffffff07))
                            .p(px(16.0))
                            .gap_3()
                            .children(items)
                            .into_element()]
                    }
                }
            }
        }))
}

fn update_draft(ctx: &UiCtx, update: impl FnOnce(&mut SettingsDraft)) {
    ctx.settings_draft.update(update);
    ctx.settings_dirty.set(true);
}
