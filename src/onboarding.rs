//! 首次运行引导状态机与持久化。
//!
//! 任何一步关闭窗口都会立即落盘，下次启动从该步骤继续；跳过本身也是持久状态。

use serde::{Deserialize, Serialize};

mod state;

/// 持久化启动器状态类型。
pub use state::LauncherState;

/// 首次运行引导步骤。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingStep {
    /// 尚未展示过欢迎页。
    #[default]
    NotOffered,
    /// 欢迎页（引导入口）。
    Offer,
    /// 认识启动器。
    Introduction,
    /// 设置启动器昵称。
    Profile,
    /// 定位或下载客户端。
    Locate,
    /// 主界面导览。
    Tour,
    /// 告别页。
    Farewell,
    /// 引导已完成。
    Completed,
    /// 用户跳过了引导。
    Skipped,
}

/// 导览停靠点。使用稳定 id 存盘，新增停靠点不会破坏已有进度。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TourStop {
    /// 启动页。
    Home,
    /// 客户端管理。
    Clients,
    /// 更新与下载。
    Updates,
    /// 设置。
    Settings,
}

impl TourStop {
    /// 全部停靠点，按导览顺序排列。
    pub const ALL: [TourStop; 4] = [
        TourStop::Home,
        TourStop::Clients,
        TourStop::Updates,
        TourStop::Settings,
    ];

    /// 返回稳定标识。
    pub fn id(self) -> &'static str {
        match self {
            TourStop::Home => "home",
            TourStop::Clients => "clients",
            TourStop::Updates => "updates",
            TourStop::Settings => "settings",
        }
    }

    /// 从持久化标识解析停靠点；未知值回到第一站。
    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|stop| stop.id() == id)
            .unwrap_or(TourStop::Home)
    }

    /// 停靠点序号（从 0 开始）。
    pub fn index(self) -> usize {
        Self::ALL
            .into_iter()
            .position(|stop| stop == self)
            .unwrap_or(0)
    }

    /// 下一站；已经是最后一站时返回 `None`。
    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// 上一站；已经是第一站时返回 `None`。
    pub fn previous(self) -> Option<Self> {
        let index = self.index();
        index.checked_sub(1).and_then(|i| Self::ALL.get(i).copied())
    }

    /// 标题。
    pub fn title(self) -> &'static str {
        match self {
            TourStop::Home => "启动页",
            TourStop::Clients => "客户端管理",
            TourStop::Updates => "更新与下载",
            TourStop::Settings => "设置",
        }
    }

    /// 说明文案。
    pub fn body(self) -> &'static str {
        match self {
            TourStop::Home => "这里汇总当前默认客户端、运行状态与可用更新，点主按钮即可启动。",
            TourStop::Clients => "扫描本机已有客户端、手动添加客户端，或切换默认启动对象。",
            TourStop::Updates => "检查更新、查看下载与校验进度、安装或回滚到旧版本。",
            TourStop::Settings => "调整网络路由、扫描范围、关闭行为和开机自启。",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_machine_advances_and_goes_back() {
        let mut state = LauncherState::default();
        assert!(state.needs_offer());
        state.enter_offer();
        assert_eq!(state.onboarding_step, OnboardingStep::Offer);
        state.begin();
        state.advance();
        assert_eq!(state.onboarding_step, OnboardingStep::Profile);
        state.back();
        assert_eq!(state.onboarding_step, OnboardingStep::Introduction);
        for expected in [
            OnboardingStep::Profile,
            OnboardingStep::Locate,
            OnboardingStep::Tour,
            OnboardingStep::Farewell,
            OnboardingStep::Completed,
        ] {
            state.advance();
            assert_eq!(state.onboarding_step, expected);
        }
        assert!(!state.onboarding_pending());
    }

    #[test]
    fn skip_is_terminal_and_persisted() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("launcher-state.json");
        let mut state = LauncherState::default();
        state.skip();
        state.save(&path).expect("保存状态");
        let loaded = LauncherState::load(&path);
        assert_eq!(loaded.onboarding_step, OnboardingStep::Skipped);
        assert!(!loaded.onboarding_pending());
    }

    #[test]
    fn corrupt_state_falls_back_to_default() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("launcher-state.json");
        std::fs::write(&path, "{not json").expect("写入损坏状态");
        assert_eq!(LauncherState::load(&path), LauncherState::default());
    }

    #[test]
    fn tour_stop_round_trips_by_stable_id() {
        for stop in TourStop::ALL {
            assert_eq!(TourStop::from_id(stop.id()), stop);
        }
        assert_eq!(TourStop::from_id("removed"), TourStop::Home);
        assert_eq!(TourStop::Home.next(), Some(TourStop::Clients));
        assert_eq!(TourStop::Settings.next(), None);
    }

    #[test]
    fn light_mode_round_trips_through_state_file() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("launcher-state.json");
        let mut state = LauncherState {
            light_mode: true,
            ..LauncherState::default()
        };
        state.save(&path).expect("保存状态");
        assert!(LauncherState::load(&path).light_mode);

        let legacy = dir.path().join("legacy-state.json");
        std::fs::write(&legacy, "{}").expect("写入旧状态");
        assert!(!LauncherState::load(&legacy).light_mode);
    }

    #[test]
    fn restart_onboarding_keeps_profile() {
        let mut state = LauncherState {
            onboarding_step: OnboardingStep::Completed,
            player_name: "Player".to_string(),
            ..LauncherState::default()
        };
        state.restart_onboarding();
        assert_eq!(state.onboarding_step, OnboardingStep::Offer);
        assert_eq!(state.player_name, "Player");
    }
}
