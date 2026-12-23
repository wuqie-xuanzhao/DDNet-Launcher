//! 面板外观设置：系统毛玻璃开关、毛玻璃不透明度与面板背景不透明度。

use serde::{Deserialize, Serialize};

/// 默认开启面板系统毛玻璃。
pub const DEFAULT_PANEL_BLUR: bool = true;
/// 默认毛玻璃不透明度（80%）。
pub const DEFAULT_PANEL_BLUR_OPACITY: u8 = 80;
/// 默认面板背景不透明度（85%）。
pub const DEFAULT_PANEL_OPACITY: u8 = 85;

/// 面板背景外观设置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct PanelAppearanceSettings {
    /// 面板背景是否启用系统毛玻璃。
    pub blur: bool,
    /// 毛玻璃不透明度（0–100）。
    pub blur_opacity: u8,
    /// 面板背景不透明度（0–100）。
    pub opacity: u8,
}

impl Default for PanelAppearanceSettings {
    fn default() -> Self {
        Self {
            blur: DEFAULT_PANEL_BLUR,
            blur_opacity: DEFAULT_PANEL_BLUR_OPACITY,
            opacity: DEFAULT_PANEL_OPACITY,
        }
    }
}
