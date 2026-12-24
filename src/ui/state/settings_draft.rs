//! 设置页可编辑草稿模型与设置合并逻辑。

use crate::models::{AppSettings, NetworkRouteConfig, NetworkRouteMode};
use crate::onboarding::LauncherState;
use crate::panel_appearance::PanelAppearanceSettings;

/// 设置页可编辑草稿。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsDraft {
    /// 网络路由模式。
    pub route_mode: NetworkRouteMode,
    /// 本地代理地址。
    pub proxy_url: String,
    /// 启动客户端后最小化面板。
    pub close_panel_after_launch: bool,
    /// 退出游戏后弹出启动器。
    pub exit_game_show_launcher: bool,
    /// 关闭主窗口行为：ask / exit / minimize_to_tray。
    pub close_behavior: String,
    /// 开机自启。
    pub autostart: bool,
    /// 启动后自动检查更新。
    pub auto_check_updates: bool,
    /// 额外信任 host（每行一个）。
    pub extra_trusted_hosts: String,
    /// 镜像前缀（每行一个）。
    pub mirror_prefixes: String,
    /// 是否使用自维护 manifest。
    pub use_manifest_source: bool,
    /// 自维护 manifest 地址。
    pub manifest_url: String,
    /// 启动器昵称。
    pub player_name: String,
    /// 面板背景外观设置（背景模糊与不透明度）。
    pub panel_appearance: PanelAppearanceSettings,
}

impl Default for SettingsDraft {
    fn default() -> Self {
        Self::from_parts(&AppSettings::default(), &LauncherState::default())
    }
}

impl SettingsDraft {
    /// 从设置与启动器状态构造草稿。
    pub fn from_parts(settings: &AppSettings, launcher: &LauncherState) -> Self {
        let (route_mode, proxy_url) = match &settings.network_route {
            Some(route) => (
                route.mode.clone(),
                route.local_proxy_url.clone().unwrap_or_default(),
            ),
            None => (NetworkRouteMode::Direct, String::new()),
        };
        Self {
            route_mode,
            proxy_url,
            close_panel_after_launch: settings.close_panel_after_launch,
            exit_game_show_launcher: settings.exit_game_show_launcher,
            close_behavior: settings.close_behavior.clone(),
            autostart: settings.autostart,
            auto_check_updates: settings.auto_check_updates,
            extra_trusted_hosts: settings.extra_trusted_hosts.join("\n"),
            mirror_prefixes: settings.mirror_prefixes.join("\n"),
            use_manifest_source: launcher.use_manifest_source,
            manifest_url: launcher.manifest_url.clone(),
            player_name: launcher.player_name.clone(),
            panel_appearance: settings.panel_appearance,
        }
    }

    /// 合并回应用设置；保留未在草稿中出现的字段。
    pub fn apply_to_settings(&self, base: &AppSettings) -> Result<AppSettings, String> {
        let route = match self.route_mode {
            NetworkRouteMode::Direct => Some(NetworkRouteConfig::direct()),
            NetworkRouteMode::AutoDetect => Some(NetworkRouteConfig {
                mode: NetworkRouteMode::AutoDetect,
                local_proxy_url: None,
            }),
            NetworkRouteMode::LocalProxy => {
                let proxy = self.proxy_url.trim();
                if proxy.is_empty() {
                    return Err(
                        "本地代理模式需要填写代理地址，例如 http://127.0.0.1:7890".to_string()
                    );
                }
                if !(proxy.starts_with("http://") || proxy.starts_with("https://")) {
                    return Err(
                        "代理地址仅支持 http:// 或 https://（当前未启用 socks 支持）".to_string(),
                    );
                }
                let parsed = reqwest::Url::parse(proxy)
                    .map_err(|error| format!("代理地址格式无效：{error}"))?;
                if parsed.host_str().is_none() {
                    return Err("代理地址缺少主机名。".to_string());
                }
                Some(NetworkRouteConfig {
                    mode: NetworkRouteMode::LocalProxy,
                    local_proxy_url: Some(proxy.to_string()),
                })
            }
        };
        let mut settings = base.clone();
        settings.network_route = route;
        settings.close_panel_after_launch = self.close_panel_after_launch;
        settings.exit_game_show_launcher = self.exit_game_show_launcher;
        settings.close_behavior = self.close_behavior.clone();
        settings.autostart = self.autostart;
        settings.auto_check_updates = self.auto_check_updates;
        settings.extra_trusted_hosts = split_hosts(&self.extra_trusted_hosts);
        settings.mirror_prefixes = split_hosts(&self.mirror_prefixes);
        settings.panel_appearance = self.panel_appearance.normalized();
        Ok(settings)
    }
}

/// 把多行/逗号分隔文本拆成 host 或前缀列表。
fn split_hosts(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}
