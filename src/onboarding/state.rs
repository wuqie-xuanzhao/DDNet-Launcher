//! 持久化启动器状态模型。

use super::{OnboardingStep, TourStop};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 持久化的启动器状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherState {
    /// 状态文件结构版本。
    pub schema_version: u32,
    /// 当前引导步骤。
    pub onboarding_step: OnboardingStep,
    /// 界面是否使用浅色模式（标题栏切换，持久化到本地状态文件）。
    pub light_mode: bool,
    /// 当前导览停靠点。
    pub tour_stop: TourStop,
    /// 启动器内显示昵称。
    pub player_name: String,
    /// 高级更新源开关：使用自维护 manifest。
    pub use_manifest_source: bool,
    /// 自维护 manifest 地址。
    pub manifest_url: String,
    /// 自定义备份目录；`None` 时使用数据根目录下的 `backups`。
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// 最近一次更新时间（UTC RFC3339）。
    pub updated_at: Option<String>,
}

impl Default for LauncherState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            onboarding_step: OnboardingStep::NotOffered,
            light_mode: false,
            tour_stop: TourStop::Home,
            player_name: String::new(),
            use_manifest_source: false,
            manifest_url: String::new(),
            backup_dir: None,
            updated_at: None,
        }
    }
}

impl LauncherState {
    /// 从磁盘读取状态；文件缺失或损坏时返回默认值。
    pub fn load(path: &Path) -> Self {
        let Ok(content) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    /// 原子写回状态文件，先写临时文件再替换。
    pub fn save(&mut self, path: &Path) -> Result<(), std::io::Error> {
        self.updated_at = Some(time::OffsetDateTime::now_utc().to_string());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// 引导是否仍待处理。
    pub fn onboarding_pending(&self) -> bool {
        !matches!(
            self.onboarding_step,
            OnboardingStep::Completed | OnboardingStep::Skipped
        )
    }

    /// 是否需要先展示欢迎页。
    pub fn needs_offer(&self) -> bool {
        self.onboarding_step == OnboardingStep::NotOffered
    }

    /// 进入欢迎页（首次启动时调用）。
    pub fn enter_offer(&mut self) {
        if self.onboarding_step == OnboardingStep::NotOffered {
            self.onboarding_step = OnboardingStep::Offer;
        }
    }

    /// 开始引导。
    pub fn begin(&mut self) {
        self.onboarding_step = OnboardingStep::Introduction;
    }

    /// 跳过整个引导。
    pub fn skip(&mut self) {
        self.onboarding_step = OnboardingStep::Skipped;
    }

    /// 将当前引导步骤前进一步。
    pub fn advance(&mut self) {
        self.onboarding_step = match self.onboarding_step {
            OnboardingStep::NotOffered | OnboardingStep::Offer => OnboardingStep::Introduction,
            OnboardingStep::Introduction => OnboardingStep::Profile,
            OnboardingStep::Profile => OnboardingStep::Locate,
            OnboardingStep::Locate => OnboardingStep::Tour,
            OnboardingStep::Tour => OnboardingStep::Farewell,
            OnboardingStep::Farewell => OnboardingStep::Completed,
            OnboardingStep::Completed | OnboardingStep::Skipped => self.onboarding_step,
        };
    }

    /// 将当前引导步骤后退一步。
    pub fn back(&mut self) {
        self.onboarding_step = match self.onboarding_step {
            OnboardingStep::Introduction => OnboardingStep::Offer,
            OnboardingStep::Profile => OnboardingStep::Introduction,
            OnboardingStep::Locate => OnboardingStep::Profile,
            OnboardingStep::Tour => OnboardingStep::Locate,
            OnboardingStep::Farewell => OnboardingStep::Tour,
            OnboardingStep::NotOffered
            | OnboardingStep::Offer
            | OnboardingStep::Completed
            | OnboardingStep::Skipped => self.onboarding_step,
        };
    }

    /// 回到欢迎页重新引导，保留昵称等偏好。
    pub fn restart_onboarding(&mut self) {
        self.onboarding_step = OnboardingStep::Offer;
        self.tour_stop = TourStop::Home;
    }

    /// 当前步骤在四段步骤条中的位置；非引导步骤返回 `None`。
    pub fn progress_index(&self) -> Option<usize> {
        match self.onboarding_step {
            OnboardingStep::Introduction => Some(0),
            OnboardingStep::Profile => Some(1),
            OnboardingStep::Locate => Some(2),
            OnboardingStep::Tour => Some(3),
            _ => None,
        }
    }
}
