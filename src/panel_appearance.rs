//! 面板外观设置：背景材质模式与各模式独立的面板不透明度。

use serde::{Deserialize, Deserializer, Serialize};

/// 默认背景材质：系统原生亚克力背景。
pub const DEFAULT_PANEL_MODE: PanelBackdropMode = PanelBackdropMode::Acrylic;
/// 默认面板不透明度（55%）：保持通透感、主题底色与文字可读性的平衡。
pub const DEFAULT_PANEL_OPACITY: u8 = 55;

/// 面板背景材质模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelBackdropMode {
    /// 毛玻璃背景模糊：系统 host backdrop 模糊 + 较低浓度底色。
    Blur,
    /// 亚克力：系统 host backdrop 模糊 + 更浓的主题着色。
    #[default]
    Acrylic,
    /// 关闭背景效果，仅保留纯色半透明面板。
    Off,
}

impl PanelBackdropMode {
    /// 设置页分段控件的展示顺序。
    pub const ALL: [Self; 3] = [Self::Blur, Self::Acrylic, Self::Off];

    /// 模式标签。
    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => "背景模糊",
            Self::Acrylic => "亚克力",
            Self::Off => "无",
        }
    }
}

/// 面板背景外观设置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PanelAppearanceSettings {
    /// 当前背景材质模式。
    pub mode: PanelBackdropMode,
    /// 背景模糊模式的面板不透明度（0–100）。
    pub blur_opacity: u8,
    /// 亚克力模式的面板不透明度（0–100）。
    pub acrylic_opacity: u8,
    /// 无背景效果时的面板不透明度（0–100）。
    pub plain_opacity: u8,
}

impl Default for PanelAppearanceSettings {
    fn default() -> Self {
        Self {
            mode: DEFAULT_PANEL_MODE,
            blur_opacity: DEFAULT_PANEL_OPACITY,
            acrylic_opacity: DEFAULT_PANEL_OPACITY,
            plain_opacity: DEFAULT_PANEL_OPACITY,
        }
    }
}

impl PanelAppearanceSettings {
    /// 读取当前模式对应的不透明度。
    pub fn active_opacity(self) -> u8 {
        match self.mode {
            PanelBackdropMode::Blur => self.blur_opacity,
            PanelBackdropMode::Acrylic => self.acrylic_opacity,
            PanelBackdropMode::Off => self.plain_opacity,
        }
    }

    /// 读取指定模式对应的不透明度。
    pub fn opacity_for(self, mode: PanelBackdropMode) -> u8 {
        match mode {
            PanelBackdropMode::Blur => self.blur_opacity,
            PanelBackdropMode::Acrylic => self.acrylic_opacity,
            PanelBackdropMode::Off => self.plain_opacity,
        }
    }

    /// 写回指定模式对应的不透明度。
    pub fn set_opacity_for(&mut self, mode: PanelBackdropMode, value: u8) {
        let value = value.min(100);
        match mode {
            PanelBackdropMode::Blur => self.blur_opacity = value,
            PanelBackdropMode::Acrylic => self.acrylic_opacity = value,
            PanelBackdropMode::Off => self.plain_opacity = value,
        }
    }

    /// 把所有模式的不透明度收敛到 0–100。
    pub fn normalized(self) -> Self {
        Self {
            mode: self.mode,
            blur_opacity: self.blur_opacity.min(100),
            acrylic_opacity: self.acrylic_opacity.min(100),
            plain_opacity: self.plain_opacity.min(100),
        }
    }
}

/// 兼容旧版 `{ blur, blur_opacity, opacity }` 配置并迁移到三模式结构。
#[derive(Default, Deserialize)]
#[serde(default)]
struct PanelAppearanceCompat {
    mode: Option<PanelBackdropMode>,
    blur: Option<bool>,
    blur_opacity: Option<u8>,
    acrylic_opacity: Option<u8>,
    plain_opacity: Option<u8>,
    opacity: Option<u8>,
}

impl<'de> Deserialize<'de> for PanelAppearanceSettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let compat = PanelAppearanceCompat::deserialize(deserializer)?;
        let defaults = Self::default();
        let old_legacy = compat.mode.is_none()
            && (compat.blur.is_some()
                || compat.opacity.is_some()
                || compat.acrylic_opacity.is_none());
        let mode = match compat.mode {
            Some(mode) => mode,
            None if compat.blur == Some(false) => PanelBackdropMode::Off,
            None => PanelBackdropMode::Acrylic,
        };
        let legacy_opacity = compat.opacity.unwrap_or(defaults.acrylic_opacity);
        let blur_opacity = if old_legacy {
            // 旧版 blur_opacity 表示模糊强度而非不透明度，迁移时回落默认浓度。
            compat.blur_opacity.map(|_| defaults.blur_opacity)
        } else {
            compat.blur_opacity
        }
        .unwrap_or(defaults.blur_opacity);
        let acrylic_opacity = compat.acrylic_opacity.unwrap_or(legacy_opacity).min(100);
        let plain_opacity = compat
            .plain_opacity
            .unwrap_or(if mode == PanelBackdropMode::Off {
                legacy_opacity
            } else {
                defaults.plain_opacity
            })
            .min(100);
        Ok(Self {
            mode,
            blur_opacity: blur_opacity.min(100),
            acrylic_opacity,
            plain_opacity,
        })
    }
}
