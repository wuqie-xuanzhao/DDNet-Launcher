//! 高级启动设置弹窗的 UI 状态操作。

use super::{ToastTone, UiCtx};
use crate::models::ClientInstallation;
use crate::ui::backend_bridge::BackendRequest;

impl UiCtx {
    /// 打开高级启动设置弹窗，并从客户端记录填充当前值。
    pub fn open_launch_options_dialog(&self, client: &ClientInstallation) {
        let options = &client.launch_options;
        self.launch_options_arguments
            .set(options.arguments.join("\n"));
        self.launch_options_env.set(
            options
                .environment
                .iter()
                .map(|item| format!("{}={}", item.key, item.value))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.launch_options_working_dir
            .set(options.working_dir.clone().unwrap_or_default());
        self.launch_options_script
            .set(options.session_config_script.clone().unwrap_or_default());
        self.launch_options_restore_snapshot
            .set(options.restore_snapshot_after_exit);
        self.launch_options_saving.set(false);
        self.launch_options_target.set(Some(client.clone()));
    }

    /// 选择本次启动使用的 `.cfg` 配置脚本。
    pub fn pick_launch_config_script(&self) {
        if self.launch_options_saving.get_untracked() {
            return;
        }
        let initial = self.launch_options_script.get_untracked();
        let initial = initial.trim();
        let initial = (!initial.is_empty()).then_some(initial);
        if self.picking_file.get_untracked() {
            return;
        }
        self.picking_file.set(true);
        let result = crate::service::pick_file_with_title(initial, "选择本次启动配置脚本（.cfg）");
        self.picking_file.set(false);
        match result {
            Ok(Some(path)) => self.launch_options_script.set(path),
            Ok(None) => {}
            Err(error) => self.notify(ToastTone::Error, format!("选择脚本失败：{error}")),
        }
    }

    /// 保存高级启动设置；解析参数列表与环境变量后交给后端校验。
    pub fn save_launch_options_dialog(&self) {
        if self.launch_options_saving.get_untracked() {
            return;
        }
        let Some(client) = self.launch_options_target.get_untracked() else {
            return;
        };
        let arguments: Vec<String> = self
            .launch_options_arguments
            .get_untracked()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        let mut environment = Vec::new();
        for line in self.launch_options_env.get_untracked().lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                self.notify(
                    ToastTone::Error,
                    format!("环境变量需要写成 KEY=VALUE：{line}"),
                );
                return;
            };
            environment.push(crate::models::LaunchEnvVar {
                key: key.trim().to_string(),
                value: value.to_string(),
            });
        }
        let working_dir = self.launch_options_working_dir.get_untracked();
        let working_dir = {
            let trimmed = working_dir.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };
        let script = self.launch_options_script.get_untracked();
        let script = {
            let trimmed = script.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };
        let options = crate::models::LaunchOptions {
            arguments,
            environment,
            working_dir,
            session_config_script: script,
            restore_snapshot_after_exit: self.launch_options_restore_snapshot.get_untracked(),
        };
        self.launch_options_saving.set(true);
        if !self.request(BackendRequest::UpdateClientLaunchOptions {
            id: client.id,
            options,
        }) {
            self.launch_options_saving.set(false);
        }
    }
}
