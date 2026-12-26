//! 主题设计令牌：深浅色自适应色板。

use nsh_core::element::AdaptiveColor;

/// 深浅色共用色值：同一声明随应用外观切换，无需重建界面。
const fn adaptive(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor {
        light: nsh_core::color::rgba(light).to_hsla(),
        dark: nsh_core::color::rgba(dark).to_hsla(),
    }
}

/// 不透明深浅色共用色值（`0xRRGGBB`）。
const fn adaptive_opaque(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor {
        light: nsh_core::color::rgb(light).to_hsla(),
        dark: nsh_core::color::rgb(dark).to_hsla(),
    }
}

/// 更深一层的背景（进度槽、开关底轨）。
pub(crate) const BG_DEEP: AdaptiveColor = adaptive_opaque(0xeef0f3, 0x15171b);
/// 输入框与搜索框背景：半透明叠层，避免深色主题下出现纯黑块。
pub(crate) const INPUT_BG: AdaptiveColor = adaptive(0xeef0f3a6, 0x3a3f48a6);
/// 分段控件选中滑块：浅色抬升白底，深色抬升灰底，避免黑白反相。
pub(crate) const SEGMENT_THUMB: AdaptiveColor = adaptive_opaque(0xffffff, 0x4a505a);
/// 面板表面基色（实际不透明度由外观设置动态合成）。
pub(crate) const SURFACE_BASE: AdaptiveColor = adaptive_opaque(0xf5f6f8, 0x2a2d34);
/// 完全透明色（用于与面板背景融为一体的未选中项）。
pub(crate) const TRANSPARENT: AdaptiveColor = adaptive(0x00000000, 0x00000000);
/// 卡片/局部面板背景：半透明叠层，略亮于面板基色以形成深色层级。
pub(crate) const PANEL: AdaptiveColor = adaptive(0xffffffa6, 0x32363ea6);
/// 次级卡片/列表行背景：半透明叠层。
pub(crate) const PANEL_ALT: AdaptiveColor = adaptive(0xeef0f3a6, 0x3a3f48a6);
/// 悬停背景。
pub(crate) const PANEL_HOVER: AdaptiveColor = adaptive(0xe2e4e9b8, 0x454a54b8);
/// 弹窗与浮层底色。
pub(crate) const POPUP: AdaptiveColor = adaptive_opaque(0xffffff, 0x2d3138);
/// 主文字色。
pub(crate) const TEXT: AdaptiveColor = adaptive_opaque(0x1a1a1c, 0xf4f4f6);
/// 次级文字色。
pub(crate) const TEXT_SOFT: AdaptiveColor = adaptive_opaque(0x3f424a, 0xd2d3d8);
/// 弱化文字色。
pub(crate) const MUTED: AdaptiveColor = adaptive_opaque(0x5f626b, 0xa8aab4);
/// 主强调色（浅色用深墨色，深色用近白；主按钮、选中项、进度、开关与运行状态）。
pub(crate) const ACCENT: AdaptiveColor = adaptive_opaque(0x1a1a1c, 0xe9e9ec);
/// 主强调色悬停态。
pub(crate) const ACCENT_HOVER: AdaptiveColor = adaptive_opaque(0x2f3035, 0xffffff);
/// 强调色淡背景。
pub(crate) const ACCENT_TINT: AdaptiveColor = adaptive(0x1a1a1c1f, 0xe9e9ec1a);
/// 强调色边框。
pub(crate) const ACCENT_LINE: AdaptiveColor = adaptive(0x1a1a1c66, 0xe9e9ec66);
/// 强调色上的文字（与强调色反相）。
pub(crate) const INK: AdaptiveColor = adaptive_opaque(0xffffff, 0x17181b);
/// 成功绿。
pub(crate) const GREEN: AdaptiveColor = adaptive_opaque(0x15803d, 0x6fe3a1);
/// 警告黄。
pub(crate) const YELLOW: AdaptiveColor = adaptive_opaque(0xb45309, 0xffcc66);
/// 错误红。
pub(crate) const RED: AdaptiveColor = adaptive_opaque(0xc42b1c, 0xff8a80);
/// 普通边框。
pub(crate) const BORDER: AdaptiveColor = adaptive(0x1a1a1c24, 0xffffff14);
/// 强边框。
pub(crate) const BORDER_STRONG: AdaptiveColor = adaptive(0x1a1a1c3d, 0xffffff2b);
/// 成功淡背景。
pub(crate) const GREEN_TINT: AdaptiveColor = adaptive(0x15803d1a, 0x6fe3a11a);
/// 警告淡背景。
pub(crate) const YELLOW_TINT: AdaptiveColor = adaptive(0xb453091a, 0xffcc661a);
/// 错误淡背景。
pub(crate) const RED_TINT: AdaptiveColor = adaptive(0xc42b1c1f, 0xff8a801f);
/// 错误悬停淡背景。
pub(crate) const RED_HOVER: AdaptiveColor = adaptive(0xc42b1c33, 0xff8a8033);
/// 成功边框。
pub(crate) const GREEN_LINE: AdaptiveColor = adaptive(0x15803d66, 0x6fe3a155);
/// 警告边框。
pub(crate) const YELLOW_LINE: AdaptiveColor = adaptive(0xb4530966, 0xffcc6655);
/// 错误边框。
pub(crate) const RED_LINE: AdaptiveColor = adaptive(0xc42b1c66, 0xff8a8055);
/// 遮罩层。
pub(crate) const OVERLAY: AdaptiveColor = adaptive(0x04050666, 0x040506c4);
/// 低强度中性叠层（深色主题用白，浅色主题用黑）。
pub(crate) const TINT_06: AdaptiveColor = adaptive(0x1a1a1c08, 0xffffff06);
/// 低强度中性叠层。
pub(crate) const TINT_07: AdaptiveColor = adaptive(0x1a1a1c0a, 0xffffff07);
/// 弱中性叠层。
pub(crate) const TINT_0A: AdaptiveColor = adaptive(0x1a1a1c0d, 0xffffff0a);
/// 控件悬停叠层。
pub(crate) const TINT_12: AdaptiveColor = adaptive(0x1a1a1c14, 0xffffff12);
/// 常规中性叠层。
pub(crate) const TINT_14: AdaptiveColor = adaptive(0x1a1a1c1c, 0xffffff14);
/// 控件按压叠层。
pub(crate) const TINT_16: AdaptiveColor = adaptive(0x1a1a1c1f, 0xffffff16);
/// 较强中性叠层。
pub(crate) const TINT_24: AdaptiveColor = adaptive(0x1a1a1c29, 0xffffff24);
/// 指示器底轨叠层。
pub(crate) const TINT_2E: AdaptiveColor = adaptive(0x1a1a1c36, 0xffffff2e);
/// 高对比中性叠层。
pub(crate) const TINT_40: AdaptiveColor = adaptive(0x1a1a1c4d, 0xffffff40);
/// 游玩热力图 1 级（低时长）。
pub(crate) const HEAT_1: AdaptiveColor = adaptive(0x1a1a1c14, 0xffffff14);
/// 游玩热力图 2 级。
pub(crate) const HEAT_2: AdaptiveColor = adaptive(0x1a1a1c33, 0xffffff33);
/// 游玩热力图 3 级。
pub(crate) const HEAT_3: AdaptiveColor = adaptive(0x1a1a1c59, 0xffffff59);
/// 游玩热力图 4 级（高时长但弱于选中态）。
pub(crate) const HEAT_4: AdaptiveColor = adaptive(0x1a1a1c99, 0xffffff99);
/// 标题栏窗口控制胶囊背景（略亮于面板表面，形成悬浮层）。
pub(crate) const TITLEBAR_BG: AdaptiveColor = adaptive(0xffffffe8, 0x333740e8);

/// 存储分析图表：缓存数据。
pub(crate) const DATA_CACHE: AdaptiveColor = adaptive_opaque(0xd97706, 0xfcd34d);
/// 存储分析图表：受管客户端。
pub(crate) const DATA_CLIENTS: AdaptiveColor = adaptive_opaque(0x7c3aed, 0xc4b5fd);
/// 存储分析图表：配置方案。
pub(crate) const DATA_CONFIG: AdaptiveColor = adaptive_opaque(0x16a34a, 0x86efac);
/// 存储分析图表：SQLite 数据库。
pub(crate) const DATA_DATABASE: AdaptiveColor = adaptive_opaque(0x2563eb, 0x93c5fd);
/// 存储分析图表：数据库备份。
pub(crate) const DATA_BACKUPS: AdaptiveColor = adaptive_opaque(0x0891b2, 0x67e8f9);
/// 存储分析图表：启动器配置。
pub(crate) const DATA_STATE: AdaptiveColor = adaptive_opaque(0x475569, 0xd7dce5);
/// 存储分析图表：其他文件。
pub(crate) const DATA_OTHER: AdaptiveColor = adaptive_opaque(0x9ca3af, 0x7b8494);
