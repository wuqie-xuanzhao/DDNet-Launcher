//! 配置页：按已安装客户端识别并管理共享 `%APPDATA%` 中的配置方案。

use super::backend_bridge::BackendRequest;
use super::shell::PAGE_TOP_PADDING;
use super::state::{ToastTone, UiCtx};
use super::theme::*;
use crate::models::{ConfigBackupEntry, ConfigProfile, ConfigProfileFileCategory};
use crate::ui::config_confirm::ConfigConfirm;
use nsh_base::button;
use nsh_core::prelude::*;

/// 账号页左侧客户端列宽。
const ACCOUNTS_CLIENT_WIDTH: f32 = 210.0;
/// 账号页右侧详情列宽。
const ACCOUNTS_DETAIL_WIDTH: f32 = 300.0;

/// 可选账号客户端。
#[derive(Clone, Copy)]
struct ProfileClientOption {
    /// 客户端类型。
    id: &'static str,
    /// 展示名称。
    title: &'static str,
    /// 提示文案。
    subtitle: &'static str,
    /// 是否检测到已安装实例。
    installed: bool,
}

/// 账号管理页。
pub(crate) fn accounts_page(ctx: &UiCtx) -> View {
    let ctx_body = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(accounts_header(ctx))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(16.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    vec![accounts_body(&ctx_body).into_element()]
                })),
        )
}

fn accounts_header(ctx: &UiCtx) -> View {
    let ctx_refresh = ctx.clone();
    let ctx_import = ctx.clone();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(t_title("配置", 28.0))
                .child(t_body(
                    "管理游戏内设置与按键等配置方案；玩家 ID、战队从配置文件自动读取，不作为配置名称。新建配置并切换到游戏内修改，退出后会保存回当前配置。",
                    13.0,
                )),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(btn_quiet(text("刷新配置"), move || {
                    ctx_refresh.refresh()
                }))
                .child(btn_secondary(text("导入配置包…"), move || {
                    let Some(path) = ctx_import.pick_config_import_file() else {
                        return;
                    };
                    ctx_import.request(BackendRequest::ImportConfigProfile { path });
                })),
        )
}

fn accounts_body(ctx: &UiCtx) -> View {
    let snapshot = ctx.snapshot.get();
    let clients = profile_client_options(ctx);
    if clients.is_empty() {
        return accounts_empty(ctx);
    }
    let selected_client = effective_client(ctx, &clients);
    let client_title = clients
        .iter()
        .find(|client| client.id == selected_client)
        .map(|client| client.title)
        .unwrap_or("DDNet");
    let profiles: Vec<ConfigProfile> = snapshot
        .config_profiles
        .iter()
        .filter(|profile| profile.client_id == selected_client)
        .cloned()
        .collect();
    let selected_profile = effective_profile(ctx, &profiles);
    let backups: Vec<ConfigBackupEntry> = snapshot
        .config_backups
        .iter()
        .filter(|backup| backup.client_id == selected_client)
        .cloned()
        .collect();
    view()
        .flex()
        .flex_row()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(16.0))
        .w_full()
        .child(client_column(
            ctx,
            &clients,
            selected_client,
            &snapshot.config_profiles,
        ))
        .child(account_list_column(
            ctx,
            selected_client,
            client_title,
            &profiles,
            selected_profile.as_ref(),
        ))
        .child(account_detail_column(
            ctx,
            selected_client,
            client_title,
            selected_profile.as_ref(),
            &backups,
        ))
}

fn profile_client_options(ctx: &UiCtx) -> Vec<ProfileClientOption> {
    let snapshot = ctx.snapshot.get();
    let installed = |client_id: &str| {
        snapshot.clients.iter().any(|client| {
            crate::client_catalog::normalize_client_id(&client.client_id) == client_id
        })
    };
    let has_profiles = |client_id: &str| {
        snapshot
            .config_profiles
            .iter()
            .any(|profile| profile.client_id == client_id)
    };
    let ddnet_family_installed = ["ddnet", "taterclient"].iter().any(|id| installed(id));
    let mut options = Vec::new();
    if ddnet_family_installed || has_profiles("ddnet") {
        options.push(ProfileClientOption {
            id: "ddnet",
            title: "DDNet",
            subtitle: "DDNet 及兼容客户端配置",
            installed: ddnet_family_installed,
        });
    }
    let qmclient_installed = installed("qmclient");
    if qmclient_installed || has_profiles("qmclient") {
        options.push(ProfileClientOption {
            id: "qmclient",
            title: "QmClient",
            subtitle: "QmClient 配置、凭据与状态",
            installed: qmclient_installed,
        });
    }
    if installed("teeworlds") {
        options.push(ProfileClientOption {
            id: "teeworlds",
            title: "Teeworlds",
            subtitle: "Teeworlds 配置",
            installed: true,
        });
    }
    options
}

fn effective_client(ctx: &UiCtx, clients: &[ProfileClientOption]) -> &'static str {
    let selected = ctx.config_profile_client.get();
    clients
        .iter()
        .find(|client| client.id == selected)
        .or_else(|| clients.first())
        .map(|client| client.id)
        .unwrap_or("ddnet")
}

fn effective_profile(ctx: &UiCtx, profiles: &[ConfigProfile]) -> Option<ConfigProfile> {
    let selected = ctx.config_profile_selected.get();
    selected
        .and_then(|id| profiles.iter().find(|profile| profile.id == id).cloned())
        .or_else(|| profiles.iter().find(|profile| profile.is_active).cloned())
        .or_else(|| profiles.first().cloned())
}

fn client_column(
    ctx: &UiCtx,
    clients: &[ProfileClientOption],
    selected_client: &str,
    all_profiles: &[ConfigProfile],
) -> View {
    let mut rows: Vec<AnyElement> = Vec::new();
    for client in clients {
        let count = all_profiles
            .iter()
            .filter(|profile| profile.client_id == client.id)
            .count();
        let target = ctx.clone();
        let id = client.id.to_string();
        let active = client.id == selected_client;
        rows.push(
            button()
                .selected(active)
                .accessibility_label(format!("选择 {} 配置", client.title))
                .on_press(move || {
                    target.config_profile_client.set(id.clone());
                    target.config_profile_selected.set(None);
                    target.config_profile_rename.set(String::new());
                    target.config_profile_rename_for.set(None);
                })
                .focus_visible(|s| {
                    s.outline(px(FOCUS_RING_WIDTH))
                        .outline_color(ACCENT)
                        .outline_offset(px(2.0))
                })
                .flex()
                .flex_col()
                .gap_1()
                .w_full()
                .p(px(12.0))
                .rounded_2xl()
                .bg(if active { ACCENT } else { TINT_06 })
                .border(px(BORDER_WIDTH))
                .border_color(if active { ACCENT } else { BORDER })
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .child(t_title(client.title, 15.0).text_color(if active {
                            INK
                        } else {
                            TEXT
                        }))
                        .child(badge(
                            count.to_string(),
                            if active { INK } else { TEXT_SOFT },
                            if active { ACCENT_TINT } else { PANEL_ALT },
                        )),
                )
                .child(
                    t_dim(
                        if client.installed {
                            client.subtitle.to_string()
                        } else {
                            "仅检测到配置，未登记客户端".to_string()
                        },
                        10.5,
                    )
                    .text_color(if active { INK } else { TEXT_SOFT }),
                )
                .into_element(),
        );
    }
    panel()
        .w(px(ACCOUNTS_CLIENT_WIDTH))
        .h_full()
        .flex_shrink_0()
        .p(px(14.0))
        .gap(px(10.0))
        .child(t_section("客户端"))
        .child(
            scroll().scrollbar(false).flex_1().min_h(px(0.0)).child(
                view()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .w_full()
                    .children(rows),
            ),
        )
        .child(t_dim(
            "只显示已安装或已识别配置的客户端；QmClient 与 DDNet 共享配置根，但分别管理配置方案。",
            10.5,
        ))
}

fn account_list_column(
    ctx: &UiCtx,
    client_id: &str,
    client_title: &str,
    profiles: &[ConfigProfile],
    selected: Option<&ConfigProfile>,
) -> View {
    let config_root = ctx
        .snapshot
        .get()
        .config_roots
        .into_iter()
        .find(|(id, _)| id == client_id)
        .map(|(_, path)| path)
        .unwrap_or_default();
    let mut content = view()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(current_account_card(client_title, profiles));
    if !config_root.is_empty() {
        content = content.child(t_dim(format!("配置根目录：{config_root}"), 10.5));
    }
    let content = content
        .child(create_account_row(ctx, client_id))
        .child(account_rows(ctx, profiles, selected));
    panel()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .p(px(16.0))
        .gap(px(12.0))
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .child(content),
        )
}

fn current_account_card(client_title: &str, profiles: &[ConfigProfile]) -> View {
    let active = profiles.iter().find(|profile| profile.is_active);
    let name = active
        .map(|profile| profile.display_name.clone())
        .unwrap_or_else(|| "未识别配置".to_string());
    let id_label = active
        .and_then(|profile| profile.identity_summary.clone())
        .map(|identity| format!("玩家 ID：{identity}"))
        .unwrap_or_else(|| "未识别玩家 ID".to_string());
    let subtitle = active
        .map(|profile| {
            format!(
                "{client_title} · {id_label} · {} 个配置文件",
                profile.files.len()
            )
        })
        .unwrap_or_else(|| format!("{client_title} 当前配置尚未保存"));
    view()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(t_body("当前游玩配置：", 12.5).text_color(TEXT_SOFT))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .w_full()
                .p(px(14.0))
                .rounded_2xl()
                .bg(TINT_06)
                .border(px(BORDER_WIDTH))
                .border_color(if active.is_some() {
                    ACCENT_LINE
                } else {
                    BORDER
                })
                .child(account_avatar(&name, active.is_some(), 52.0))
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(t_title(name, 21.0))
                        .child(t_dim(subtitle, 11.5)),
                ),
        )
}

fn create_account_row(ctx: &UiCtx, client_id: &str) -> View {
    let ctx_input = ctx.clone();
    let input = text_input(
        ctx.config_profile_name,
        "新配置名称，例如：默认配置 / 竞速 / 测试",
        move |value| ctx_input.config_profile_name.set(value),
    );
    let ctx_save = ctx.clone();
    let client_id = client_id.to_string();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .child(view().flex_1().min_w(px(0.0)).child(input))
        .child(btn_primary(text("新建配置并使用"), move || {
            let name = ctx_save
                .config_profile_name
                .get_untracked()
                .trim()
                .to_string();
            if name.is_empty() {
                ctx_save.notify(ToastTone::Error, "请先填写配置名称。".to_string());
                return;
            }
            if ctx_save.request(BackendRequest::CreateConfigProfile {
                client_id: client_id.clone(),
                name,
            }) {
                ctx_save.config_profile_name.set(String::new());
            }
        }))
}

fn account_rows(ctx: &UiCtx, profiles: &[ConfigProfile], selected: Option<&ConfigProfile>) -> View {
    let selected_id = selected.map(|profile| profile.id.as_str());
    let mut rows = vec![t_section(format!("已保存配置（{}）", profiles.len())).into_element()];
    if profiles.is_empty() {
        rows.push(
            t_body(
                "还没有保存的配置。当前共享配置已自动识别，可填写名称后新建第一个配置。",
                12.0,
            )
            .into_element(),
        );
    }
    for profile in profiles {
        rows.push(
            profile_card(ctx, profile, selected_id == Some(profile.id.as_str())).into_element(),
        );
    }
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .children(rows)
}

fn profile_card(ctx: &UiCtx, profile: &ConfigProfile, selected: bool) -> ButtonElement {
    let target = ctx.clone();
    let id = profile.id.clone();
    let rename_id = profile.id.clone();
    let rename_name = profile.display_name.clone();
    let identity = profile
        .identity_summary
        .clone()
        .map(|identity| format!("玩家 ID：{identity}"))
        .unwrap_or_else(|| "未识别玩家 ID".to_string());
    button()
        .selected(selected)
        .accessibility_label(format!("选择配置 {}", profile.display_name))
        .on_press(move || {
            target.config_profile_selected.set(Some(id.clone()));
            target.config_profile_rename.set(rename_name.clone());
            target
                .config_profile_rename_for
                .set(Some(rename_id.clone()));
        })
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .p(px(12.0))
        .rounded_2xl()
        .bg(if selected { ACCENT_TINT } else { TINT_06 })
        .border(px(BORDER_WIDTH))
        .border_color(if selected { ACCENT_LINE } else { BORDER })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .min_w(px(0.0))
                .child(account_avatar(
                    &profile.display_name,
                    profile.is_active,
                    36.0,
                ))
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(t_body(profile.display_name.clone(), 14.0).text_color(TEXT))
                        .child(t_dim(
                            format!("{identity} · {} 个文件", profile.files.len()),
                            11.0,
                        )),
                ),
        )
        .child(if profile.is_active {
            badge("当前", INK, ACCENT).into_element()
        } else {
            view().into_element()
        })
}

fn account_avatar(name: &str, active: bool, size: f32) -> View {
    let initial = name
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string());
    view()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.28))
        .bg(if active { ACCENT } else { PANEL_ALT })
        .border(px(BORDER_WIDTH))
        .border_color(if active { ACCENT } else { BORDER_STRONG })
        .child(t_title(initial, size * 0.44).text_color(if active { INK } else { TEXT_SOFT }))
}

fn account_detail_column(
    ctx: &UiCtx,
    client_id: &str,
    client_title: &str,
    selected: Option<&ConfigProfile>,
    backups: &[ConfigBackupEntry],
) -> View {
    let mut children = vec![t_section("配置详情").into_element()];
    if let Some(profile) = selected {
        children.extend(profile_detail_elements(ctx, profile));
    } else {
        children.push(
            t_body(
                "还没有可管理的配置。请先安装对应客户端，或在左侧选择已有配置的客户端。",
                12.0,
            )
            .into_element(),
        );
    }
    children.push(backup_section(ctx, client_id, client_title, backups));
    panel()
        .w(px(ACCOUNTS_DETAIL_WIDTH))
        .h_full()
        .flex_shrink_0()
        .p(px(16.0))
        .child(
            scroll().scrollbar(false).flex_1().min_h(px(0.0)).child(
                view()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .w_full()
                    .children(children),
            ),
        )
}

fn profile_detail_elements(ctx: &UiCtx, profile: &ConfigProfile) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let identity = profile
        .identity_summary
        .clone()
        .map(|identity| format!("玩家 ID（来自配置）：{identity}"))
        .unwrap_or_else(|| "玩家 ID（来自配置）：未识别".to_string());
    out.push(
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .w_full()
            .child(account_avatar(
                &profile.display_name,
                profile.is_active,
                44.0,
            ))
            .child(
                view()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w(px(0.0))
                    .child(t_title(profile.display_name.clone(), 18.0))
                    .child(t_dim(identity, 11.0)),
            )
            .into_element(),
    );
    out.push(rename_config_row(ctx, profile));
    out.push(
        view()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(t_dim(format!("文件：{}", profile.files.join("、")), 11.0))
            .child(t_dim(
                format!("更新时间：{}", short_time(&profile.updated_at)),
                10.5,
            ))
            .child(t_dim(credential_summary(profile), 10.5))
            .into_element(),
    );
    out.push(detail_action_buttons(ctx, profile));
    out.push(
        t_dim(
            "新建配置并切换后，到游戏内修改设置/按键，退出时自动保存回该配置；切换或恢复前都会自动备份当前共享配置。",
            10.5,
        )
        .into_element(),
    );
    out
}

fn rename_config_row(ctx: &UiCtx, profile: &ConfigProfile) -> AnyElement {
    let ctx_input = ctx.clone();
    let input = text_input(ctx.config_profile_rename, "配置名称", move |value| {
        ctx_input.config_profile_rename.set(value)
    });
    let ctx_rename = ctx.clone();
    let profile_id = profile.id.clone();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .child(view().flex_1().min_w(px(0.0)).child(input))
        .child(btn_secondary(text("重命名"), move || {
            let name = ctx_rename
                .config_profile_rename
                .get_untracked()
                .trim()
                .to_string();
            if name.is_empty() {
                ctx_rename.notify(ToastTone::Error, "配置名称不能为空。".to_string());
                return;
            }
            ctx_rename.request(BackendRequest::RenameConfigProfile {
                profile_id: profile_id.clone(),
                name,
            });
        }))
        .into_element()
}

fn detail_action_buttons(ctx: &UiCtx, profile: &ConfigProfile) -> AnyElement {
    let mut row = view().flex().flex_row().flex_wrap().gap_2().w_full();
    if !profile.is_active {
        let ctx_apply = ctx.clone();
        let id = profile.id.clone();
        let name = profile.display_name.clone();
        let has_machine_local = profile_has_machine_local(profile);
        row = row.child(btn_primary(text("切换到此配置"), move || {
            request_apply_config(&ctx_apply, id.clone(), name.clone(), has_machine_local);
        }));
    } else {
        row = row.child(badge("当前生效", GREEN, GREEN_TINT));
    }
    let ctx_save = ctx.clone();
    let id_save = profile.id.clone();
    row = row.child(btn_secondary(text("保存当前到此配置"), move || {
        ctx_save.request(BackendRequest::SaveConfigProfile {
            profile_id: id_save.clone(),
        });
    }));
    let ctx_copy = ctx.clone();
    let id_copy = profile.id.clone();
    row = row.child(btn_quiet(text("复制配置"), move || {
        ctx_copy.request(BackendRequest::DuplicateConfigProfile {
            profile_id: id_copy.clone(),
        });
    }));
    let ctx_export = ctx.clone();
    let id_export = profile.id.clone();
    let name_export = profile.display_name.clone();
    let sensitive = profile_contains_sensitive(profile);
    row = row.child(btn_quiet(text("导出"), move || {
        request_export_config(
            &ctx_export,
            id_export.clone(),
            name_export.clone(),
            sensitive,
        );
    }));
    if !profile.is_active {
        let ctx_delete = ctx.clone();
        let id_delete = profile.id.clone();
        row = row.child(btn_quiet(text("删除"), move || {
            ctx_delete.request(BackendRequest::DeleteConfigProfile {
                profile_id: id_delete.clone(),
            });
        }));
    }
    row.into_element()
}

fn backup_section(
    ctx: &UiCtx,
    client_id: &str,
    client_title: &str,
    backups: &[ConfigBackupEntry],
) -> AnyElement {
    let mut children = vec![
        t_section("自动备份").into_element(),
        t_dim(
            format!(
                "{client_title} 已保留 {} 份自动备份（最多 20 份），可一键恢复",
                backups.len()
            ),
            11.0,
        )
        .into_element(),
    ];
    for backup in backups.iter().take(6) {
        let ctx_restore = ctx.clone();
        let client_id = client_id.to_string();
        let backup_id = backup.id.clone();
        let has_machine_local = backup
            .files
            .iter()
            .any(|path| path.ends_with("voice_machine_id.txt"));
        children.push(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .w_full()
                .p(px(10.0))
                .rounded_xl()
                .bg(TINT_06)
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(t_body(backup.reason.clone(), 11.5).text_color(TEXT))
                        .child(t_dim(
                            format!(
                                "{} · {} 个文件",
                                short_time(&backup.created_at),
                                backup.files.len()
                            ),
                            10.5,
                        )),
                )
                .child(btn_quiet(text("恢复"), move || {
                    request_restore_config(
                        &ctx_restore,
                        client_id.clone(),
                        backup_id.clone(),
                        has_machine_local,
                    );
                }))
                .into_element(),
        );
    }
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .children(children)
        .into_element()
}

fn short_time(value: &str) -> String {
    value.replace('T', " ").chars().take(19).collect::<String>()
}

fn profile_has_machine_local(profile: &ConfigProfile) -> bool {
    profile
        .file_entries
        .iter()
        .any(|entry| entry.category == ConfigProfileFileCategory::MachineLocal)
        || profile
            .files
            .iter()
            .any(|path| path.ends_with("voice_machine_id.txt"))
}

fn profile_contains_sensitive(profile: &ConfigProfile) -> bool {
    profile.client_id == "qmclient"
        || profile.file_entries.iter().any(|entry| {
            matches!(
                entry.category,
                ConfigProfileFileCategory::Credential
                    | ConfigProfileFileCategory::MachineLocal
                    | ConfigProfileFileCategory::Content
            )
        })
}

fn credential_summary(profile: &ConfigProfile) -> String {
    if profile.client_id != "qmclient" {
        return "凭据：该客户端不收集凭据文件".to_string();
    }
    let credentials = profile
        .file_entries
        .iter()
        .filter(|entry| entry.category == ConfigProfileFileCategory::Credential)
        .count();
    let machine_local = profile
        .file_entries
        .iter()
        .filter(|entry| entry.category == ConfigProfileFileCategory::MachineLocal)
        .count();
    let content = profile
        .file_entries
        .iter()
        .filter(|entry| entry.category == ConfigProfileFileCategory::Content)
        .count();
    format!(
        "凭据：{}；机器本地：{}；配置包：{}（不展示文件内容）",
        if credentials > 0 {
            format!("已包含 {credentials} 项")
        } else {
            "未包含".to_string()
        },
        if machine_local > 0 {
            format!("已包含 {machine_local} 项")
        } else {
            "未包含".to_string()
        },
        content
    )
}

fn request_apply_config(
    ctx: &UiCtx,
    profile_id: String,
    display_name: String,
    has_machine_local: bool,
) {
    if has_machine_local {
        ctx.config_confirm
            .set(Some(ConfigConfirm::ApplyMachineLocal {
                profile_id,
                display_name,
            }));
    } else {
        ctx.request(BackendRequest::ApplyConfigProfile {
            profile_id,
            allow_machine_local: false,
        });
    }
}

fn request_export_config(ctx: &UiCtx, profile_id: String, display_name: String, sensitive: bool) {
    if sensitive {
        ctx.config_confirm.set(Some(ConfigConfirm::Export {
            profile_id,
            display_name,
        }));
    } else {
        ctx.request(BackendRequest::ExportConfigProfile { profile_id });
    }
}

fn request_restore_config(
    ctx: &UiCtx,
    client_id: String,
    backup_id: String,
    has_machine_local: bool,
) {
    if has_machine_local {
        ctx.config_confirm
            .set(Some(ConfigConfirm::RestoreMachineLocal {
                client_id,
                backup_id,
            }));
    } else {
        ctx.request(BackendRequest::RestoreConfigBackup {
            client_id,
            backup_id,
            allow_machine_local: false,
        });
    }
}

fn accounts_empty(ctx: &UiCtx) -> View {
    let ctx_scan = ctx.clone();
    let ctx_clients = ctx.clone();
    panel()
        .w_full()
        .p(px(32.0))
        .gap_4()
        .items_center()
        .child(t_title("尚未检测到可管理配置的客户端", 20.0))
        .child(
            t_body(
                "安装或登记 DDNet / QmClient / Teeworlds 后，配置页会自动识别 %APPDATA% 下的现有配置；未安装的 Teeworlds 不会显示。",
                12.5,
            )
            .text_center(),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .gap_2()
                .child(btn_primary(text("扫描本机客户端"), move || {
                    ctx_scan.request(BackendRequest::ScanClients);
                }))
                .child(btn_secondary(text("打开客户端管理"), move || {
                    ctx_clients.go_to_page(super::state::Page::Clients)
                })),
        )
}
