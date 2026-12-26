//! 自定义圆角线框图标：统一 24 视口、2.2 描边、圆头圆角。

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

/// 图标集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    /// 启动台（播放）。
    Play,
    /// 切换（默认客户端）。
    Swap,
    /// 游戏手柄（上次游玩信息）。
    Gamepad,
    /// 游玩日历。
    Calendar,
    /// 客户端管理（网格）。
    Grid,
    /// 更新（刷新）。
    Refresh,
    /// 设置（滑杆）。
    Settings,
    /// 搜索（放大镜）。
    Search,
    /// 选中（对勾）。
    Check,
    /// 游玩时长趋势上升。
    TrendUp,
    /// 游玩时长趋势下降。
    TrendDown,
    /// 游玩时长趋势持平。
    TrendFlat,
    /// 快捷方式（显示器）。
    Monitor,
    /// 文件夹（数据目录、备份位置）。
    Folder,
    /// 文件（存储分析明细）。
    File,
    /// 清理 / 删除（清理过期缓存）。
    Trash,
    /// 网络与连接（地球）。
    Globe,
    /// 数据库与存储（圆柱体）。
    Database,
    /// 关于与说明（信息）。
    Info,
    /// 认识启动器（星芒）。
    Sparkles,
    /// 定位客户端（靶心）。
    Target,
    /// 下载（向下箭头）。
    Download,
    /// 熟悉界面（指南针）。
    Compass,
    /// 最小化。
    Minimize,
    /// 浅色模式（太阳，深色时点击切换）。
    Sun,
    /// 深色模式（月亮，浅色时点击切换）。
    Moon,
    /// 关闭。
    Close,
    /// 电源（退出）。
    Power,
    /// 向下展开（分组已展开）。
    ChevronDown,
    /// 向左展开（上一月）。
    ChevronLeft,
    /// 向右展开（分组已折叠）。
    ChevronRight,
}

impl Icon {
    fn markup(self) -> &'static str {
        match self {
            Icon::Play => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M8 5.2v13.6a1.2 1.2 0 0 0 1.84 1.02l10.2-6.8a1.2 1.2 0 0 0 0-2.04L9.84 4.18A1.2 1.2 0 0 0 8 5.2z"/></svg>"##
            }
            Icon::Swap => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8h13"/><path d="m14 5 3 3-3 3"/><path d="M20 16H7"/><path d="m10 13-3 3 3 3"/></svg>"##
            }
            Icon::Gamepad => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"><path d="M7.5 8.5h9a5.5 5.5 0 0 1 5.3 7l-.6 2.3a2.3 2.3 0 0 1-4.0 1L15.8 17H8.2l-1.4 1.6a2.3 2.3 0 0 1-4-1l-.6-2.3a5.5 5.5 0 0 1 5.3-7z"/><path d="M8 11.5v3M6.5 13h3"/><circle cx="16" cy="12" r="0.9" fill="currentColor" stroke="none"/><circle cx="18.2" cy="14" r="0.9" fill="currentColor" stroke="none"/></svg>"##
            }
            Icon::Calendar => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="5" width="17" height="15.5" rx="2.8"/><path d="M8 3.2V6.5M16 3.2V6.5M3.5 10h17"/></svg>"##
            }
            Icon::Grid => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/></svg>"##
            }
            Icon::Refresh => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.5 12a8.5 8.5 0 0 1-14.6 5.9L3.5 15.5"/><path d="M3.5 20.5v-5h5"/><path d="M3.5 12a8.5 8.5 0 0 1 14.6-5.9l2.4 2.4"/><path d="M20.5 3.5v5h-5"/></svg>"##
            }
            Icon::Settings => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h8"/><path d="M18 7h2"/><circle cx="15" cy="7" r="2.4"/><path d="M4 17h2"/><path d="M12 17h8"/><circle cx="9" cy="17" r="2.4"/></svg>"##
            }
            Icon::Search => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m20 20-4.3-4.3"/></svg>"##
            }
            Icon::Check => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>"##
            }
            Icon::TrendUp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 16 6-6 4 4 6-7"/><path d="M15 7h5v5"/></svg>"##
            }
            Icon::TrendDown => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 8 6 6 4-4 6 7"/><path d="M15 17h5v-5"/></svg>"##
            }
            Icon::TrendFlat => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h15"/><path d="m15 8 4 4-4 4"/></svg>"##
            }
            Icon::Folder | Icon::Globe | Icon::Database | Icon::Info => self.settings_markup(),
            Icon::Monitor | Icon::File | Icon::Trash => self.settings_markup(),
            Icon::Sparkles => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M11 3.8l1.7 4.5 4.5 1.7-4.5 1.7L11 16.2l-1.7-4.5L4.8 10l4.5-1.7z"/><path d="M18.2 14.5l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z"/></svg>"##
            }
            Icon::Target => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="4.5"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/></svg>"##
            }
            Icon::Download => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.5v11.5"/><path d="m7.5 11 4.5 4.5L16.5 11"/><path d="M4.5 20h15"/></svg>"##
            }
            Icon::Compass => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="m15.8 8.2-2.2 5.4-5.4 2.2 2.2-5.4z"/></svg>"##
            }
            Icon::Minimize => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"##
            }
            Icon::Sun => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.8v2.2M12 19v2.2M4.5 4.5l1.6 1.6M17.9 17.9l1.6 1.6M2.8 12H5M19 12h2.2M4.5 19.5l1.6-1.6M17.9 6.1l1.6-1.6"/></svg>"##
            }
            Icon::Moon => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.5 14.2A8.8 8.8 0 0 1 9.8 3.5a7.2 7.2 0 1 0 10.7 10.7z"/></svg>"##
            }
            Icon::Close => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l12 12M18 6 6 18"/></svg>"##
            }
            Icon::Power => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.2v8.4"/><path d="M6.6 6.4a7.6 7.6 0 1 0 10.8 0"/></svg>"##
            }
            Icon::ChevronDown => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##
            }
            Icon::ChevronLeft => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m15 6-6 6 6 6"/></svg>"##
            }
            Icon::ChevronRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"##
            }
        }
    }

    /// 设置页分类与存储页面使用的图标集合。
    fn settings_markup(self) -> &'static str {
        match self {
            Icon::Folder => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/></svg>"##
            }
            Icon::Globe => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17"/><path d="M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5c-2.4-2.3-3.6-5.1-3.6-8.5S9.6 5.8 12 3.5z"/></svg>"##
            }
            Icon::Database => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="6" rx="7.5" ry="3"/><path d="M4.5 6v6c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3V6"/><path d="M4.5 12v6c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3v-6"/></svg>"##
            }
            Icon::Monitor => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="12.5" rx="2.6"/><path d="M8 20.5h8M12 16.5v4"/></svg>"##
            }
            Icon::File => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 3.5h6.8l4.7 4.7v11.3a1.5 1.5 0 0 1-1.5 1.5h-10a1.5 1.5 0 0 1-1.5-1.5V5a1.5 1.5 0 0 1 1.5-1.5z"/><path d="M13 3.5v5h5"/></svg>"##
            }
            Icon::Trash => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16"/><path d="M9.5 3.5h5"/><path d="M6.5 7l.8 12.1A1.8 1.8 0 0 0 9.1 20.8h5.8a1.8 1.8 0 0 0 1.8-1.7L17.5 7"/><path d="M10 11v5.5M14 11v5.5"/></svg>"##
            }
            _ => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5"/><circle cx="12" cy="7.7" r="1" fill="currentColor" stroke="none"/></svg>"##
            }
        }
    }
}

/// 渲染指定图标，颜色跟随 `color`（映射到 SVG `currentColor`）。
pub(crate) fn icon(kind: Icon, size: f32, color: AdaptiveColor) -> Svg {
    svg(ImageSrc::svg_markup(kind.markup()))
        .w(px(size))
        .h(px(size))
        .text_color(color)
}
