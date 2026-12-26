//! 设置页面：左侧分类导航 + 右侧分区主面板，以及各分区共享的设置行组件。

mod about;
mod appearance;
mod client_shortcuts;
mod helpers;
mod launch;
mod network;
mod profile;
mod storage;
mod update_source;

use super::backend_bridge::BackendRequest;
use super::icons::{icon, Icon};
use super::shell::PAGE_TOP_PADDING;
use super::state::{ToastTone, UiCtx};
use super::theme::*;
use helpers::saved_draft;
use nsh_base::button;
use nsh_core::prelude::*;

pub(super) use helpers::{
    draft_area, draft_changed, draft_input, draft_toggle_row, field_dirty, setting_divider,
    setting_label, setting_label_marked, setting_note, setting_row, setting_row_layout,
    setting_stack_row, setting_stack_row_layout, settings_group, t_group, update_draft,
    SETTINGS_INLINE_INPUT_WIDTH,
};

/// 设置页左侧分类导航宽度。
const SETTINGS_NAV_WIDTH: f32 = 232.0;

/// 设置页左侧导航分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    /// 界面外观。
    Appearance,
    /// 启动与关闭行为。
    Launch,
    /// 网络与下载。
    Network,
    /// 高级更新源。
    UpdateSource,
    /// 客户端目录与快捷方式。
    ClientShortcut,
    /// 玩家昵称与首次引导。
    Profile,
    /// 存储与备份。
    Storage,
    /// 关于与自更新检查。
    About,
}

impl SettingsSection {
    /// 全部设置分类，按左侧导航展示顺序排列。
    const ALL: [SettingsSection; 8] = [
        SettingsSection::Appearance,
        SettingsSection::Launch,
        SettingsSection::Network,
        SettingsSection::UpdateSource,
        SettingsSection::ClientShortcut,
        SettingsSection::Profile,
        SettingsSection::Storage,
        SettingsSection::About,
    ];

    /// 分类显示名称。
    fn title(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "界面外观",
            SettingsSection::Launch => "启动与关闭",
            SettingsSection::Network => "网络与下载",
            SettingsSection::UpdateSource => "更新源",
            SettingsSection::ClientShortcut => "客户端与快捷方式",
            SettingsSection::Profile => "玩家与引导",
            SettingsSection::Storage => "存储与备份",
            SettingsSection::About => "关于",
        }
    }

    /// 分类说明（显示在右侧主面板标题下方）。
    fn description(self) -> &'static str {
        match self {
            SettingsSection::Appearance => {
                "调整面板背景材质（背景模糊 / 亚克力 / 无）与各自的不透明度；改动在设置页实时预览，保存后生效。"
            }
            SettingsSection::Launch => {
                "控制启动客户端后的面板行为、退出游戏后的窗口恢复、关闭主窗口方式、开机自启与自动检查更新。"
            }
            SettingsSection::Network => {
                "选择直连、自动检测系统代理或本地代理，并维护额外信任的下载域名与公共反代前缀。"
            }
            SettingsSection::UpdateSource => {
                "默认按客户端内置来源检查更新；需要自定义清单时可开启自维护 manifest 更新源。"
            }
            SettingsSection::ClientShortcut => {
                "查看默认客户端目录、探测磁盘空间，并为默认客户端创建桌面或开始菜单快捷方式。"
            }
            SettingsSection::Profile => {
                "设置启动器内显示的昵称，或重新播放首次引导与界面导览。"
            }
            SettingsSection::Storage => {
                "按分类查看缓存、受管客户端、配置方案、数据库与备份的占用明细，清理过期缓存并校验备份是否可恢复。"
            }
            SettingsSection::About => "查看当前版本、数据与缓存位置，以及检查启动器自身更新。",
        }
    }

    /// 左侧导航分组标题。
    fn group(self) -> &'static str {
        match self {
            SettingsSection::Appearance => "界面",
            SettingsSection::Launch | SettingsSection::Network | SettingsSection::UpdateSource => {
                "行为"
            }
            SettingsSection::ClientShortcut | SettingsSection::Profile => "客户端",
            SettingsSection::Storage => "数据",
            SettingsSection::About => "其他",
        }
    }

    /// 左侧导航与分区标题使用的图标。
    fn icon(self) -> Icon {
        match self {
            SettingsSection::Appearance => Icon::Settings,
            SettingsSection::Launch => Icon::Power,
            SettingsSection::Network => Icon::Globe,
            SettingsSection::UpdateSource => Icon::Download,
            SettingsSection::ClientShortcut => Icon::Monitor,
            SettingsSection::Profile => Icon::Sparkles,
            SettingsSection::Storage => Icon::Database,
            SettingsSection::About => Icon::Info,
        }
    }

    /// 搜索关键字（中英文同义词，供左侧搜索过滤）。
    fn keywords(self) -> &'static str {
        match self {
            SettingsSection::Appearance => {
                "外观 界面 主题 背景 模糊 毛玻璃 亚克力 透明 不透明度 玻璃 appearance theme backdrop acrylic blur opacity"
            }
            SettingsSection::Launch => {
                "启动 关闭 最小化 托盘 开机 自启 自动更新 退出 窗口 launch close tray autostart"
            }
            SettingsSection::Network => {
                "网络 下载 代理 路由 镜像 反代 host 信任 直连 系统代理 proxy network mirror"
            }
            SettingsSection::UpdateSource => "更新 更新源 manifest 清单 地址 高级 update source",
            SettingsSection::ClientShortcut => {
                "客户端 快捷方式 桌面 开始菜单 磁盘 默认 目录 shortcut client disk"
            }
            SettingsSection::Profile => "玩家 昵称 名字 引导 导览 资料 profile name tour onboarding",
            SettingsSection::Storage => {
                "存储 备份 恢复 数据目录 缓存 数据库 配置 清理 占用 分析 统计 图表 校验 删除 backup storage restore database cache analysis report verify"
            }
            SettingsSection::About => "关于 版本 更新 检查 许可证 字体 about version license",
        }
    }

    /// 关键字是否命中当前搜索词（忽略大小写）。
    fn matches_query(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        self.title().to_lowercase().contains(&query)
            || self.description().to_lowercase().contains(&query)
            || self.keywords().to_lowercase().contains(&query)
    }
}

/// 设置页面。
pub(crate) fn settings_page(ctx: &UiCtx) -> View {
    let ctx_body = ctx.clone();
    view()
        .size_full()
        .flex()
        .flex_col()
        .px(px(34.0))
        .pt(px(PAGE_TOP_PADDING))
        .pb(px(24.0))
        .gap(px(18.0))
        .child(settings_header(ctx))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(16.0))
                .w_full()
                .child(settings_nav(ctx))
                .child(
                    scroll()
                        .scrollbar(false)
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .w_full()
                        .child(dynamic(move || -> Vec<AnyElement> {
                            vec![settings_section_body(&ctx_body).into_element()]
                        })),
                ),
        )
}

/// 设置页右上角操作区高度（与按钮统一），固定标题行高度避免按钮出现时页面下沉。
const SETTINGS_HEADER_HEIGHT: f32 = 42.0;

/// 设置页标题与未保存操作区。
fn settings_header(ctx: &UiCtx) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .w_full()
        .h(px(SETTINGS_HEADER_HEIGHT))
        .child(t_title("设置", 28.0))
        .child(settings_actions(ctx))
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

/// 左侧分类导航：搜索框 + 分类列表 + 版本信息。
fn settings_nav(ctx: &UiCtx) -> View {
    let ctx_search = ctx.clone();
    let ctx_rows = ctx.clone();
    panel()
        .w(px(SETTINGS_NAV_WIDTH))
        .h_full()
        .flex_shrink_0()
        .p(px(12.0))
        .gap(px(10.0))
        .child(
            text_input(
                ctx.settings_search,
                "搜索设置（如：备份、代理）",
                move |value| {
                    ctx_search.settings_search.set(value);
                },
            )
            .border_color(BORDER),
        )
        .child(
            scroll()
                .scrollbar(false)
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(dynamic(move || -> Vec<AnyElement> {
                    settings_nav_rows(&ctx_rows)
                })),
        )
        .child(settings_nav_footer())
}

/// 根据搜索词过滤分类并按分组渲染导航项。
fn settings_nav_rows(ctx: &UiCtx) -> Vec<AnyElement> {
    let query = ctx.settings_search.get();
    let selected = ctx.settings_section.get();
    let matching: Vec<SettingsSection> = SettingsSection::ALL
        .iter()
        .copied()
        .filter(|section| section.matches_query(&query))
        .collect();
    if matching.is_empty() {
        return vec![view()
            .w_full()
            .px(px(8.0))
            .py(px(6.0))
            .child(t_dim("没有匹配的设置项。", 11.5))
            .into_element()];
    }
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut current_group = "";
    for section in matching {
        if section.group() != current_group {
            current_group = section.group();
            rows.push(settings_nav_group(current_group).into_element());
        }
        rows.push(settings_nav_item(ctx, section, section == selected).into_element());
    }
    rows
}

/// 左侧导航分组标题。
fn settings_nav_group(title: &'static str) -> View {
    view().w_full().px(px(10.0)).pt(px(8.0)).pb(px(2.0)).child(
        text(title)
            .font_family(FONT_BODY)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(10.5))
            .text_color(MUTED),
    )
}

/// 单个设置分类导航项。
fn settings_nav_item(ctx: &UiCtx, section: SettingsSection, selected: bool) -> ButtonElement {
    let ctx_click = ctx.clone();
    button()
        .selected(selected)
        .accessibility_label(format!("设置分类：{}", section.title()))
        .on_press(move || {
            ctx_click.settings_section.set(section);
            if section == SettingsSection::Storage {
                ctx_click.load_storage();
            }
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .h(px(40.0))
        .px(px(10.0))
        .flex_shrink_0()
        .rounded_xl()
        .bg(if selected { ACCENT } else { TRANSPARENT })
        .hover(|style| {
            if selected {
                style.bg(ACCENT_HOVER)
            } else {
                style.bg(PANEL_ALT)
            }
        })
        .focus_visible(|s| {
            s.outline(px(FOCUS_RING_WIDTH))
                .outline_color(ACCENT)
                .outline_offset(px(2.0))
        })
        .transition_colors()
        .duration(MOTION_FAST)
        .ease_out()
        .child(icon(
            section.icon(),
            16.0,
            if selected { INK } else { TEXT_SOFT },
        ))
        .child(
            text(section.title())
                .font_family(FONT_BODY)
                .text_size(px(12.5))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if selected { INK } else { TEXT_SOFT }),
        )
}

/// 左侧导航底部的版本信息。
fn settings_nav_footer() -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .px(px(6.0))
        .pt(px(6.0))
        .child(logo_mark(24.0))
        .child(
            text(format!("DDNet Launcher v{}", env!("CARGO_PKG_VERSION")))
                .font_family(FONT_BODY)
                .text_size(px(11.0))
                .text_color(TEXT_SOFT)
                .number_of_lines(1u32)
                .truncate()
                .flex_1()
                .min_w(px(0.0)),
        )
}

/// 右侧主面板：当前分类的标题与设置分组。
fn settings_section_body(ctx: &UiCtx) -> View {
    let section = ctx.settings_section.get();
    let content = match section {
        SettingsSection::Appearance => appearance::appearance_section(ctx),
        SettingsSection::Launch => launch::launch_section(ctx),
        SettingsSection::Network => network::network_section(ctx),
        SettingsSection::UpdateSource => update_source::update_source_section(ctx),
        SettingsSection::ClientShortcut => client_shortcuts::client_shortcut_section(ctx),
        SettingsSection::Profile => profile::profile_section(ctx),
        SettingsSection::Storage => storage::storage_section(ctx),
        SettingsSection::About => about::about_section(ctx),
    };
    view()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .w_full()
        .pb(px(12.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(icon(section.icon(), 20.0, TEXT))
                .child(t_title(section.title(), 21.0)),
        )
        .child(content)
}

fn cancel_settings(ctx: &UiCtx) {
    if ctx.settings_saving.get_untracked() {
        return;
    }
    ctx.settings_draft.set(saved_draft(ctx));
    ctx.settings_dirty.set(false);
    ctx.notify(ToastTone::Info, "已取消未保存的修改。".to_string());
}

fn save_settings(ctx: &UiCtx) {
    if ctx.settings_saving.get_untracked() {
        return;
    }
    if ctx.storage_busy.get_untracked().is_some() {
        ctx.notify(
            ToastTone::Info,
            "存储恢复或备份操作进行中，请稍后再保存设置。".to_string(),
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_search_matches_titles_and_keywords() {
        assert!(SettingsSection::Storage.matches_query("备份"));
        assert!(SettingsSection::Storage.matches_query("CACHE"));
        assert!(SettingsSection::Storage.matches_query("数据库"));
        assert!(SettingsSection::Network.matches_query("代理"));
        assert!(SettingsSection::UpdateSource.matches_query("MANIFEST"));
        assert!(!SettingsSection::About.matches_query("代理"));
        assert!(SettingsSection::About.matches_query("  "));
    }
}
