//! nsh 纯 Rust 桌面界面。

mod accounts;
mod app;
mod backend_bridge;
mod client_presentation;
mod clients;
mod config_confirm;
mod dialogs;
mod event_handler;
mod fatal;
mod home;
mod icons;
mod locate;
mod onboarding;
mod panel_surface;
mod settings;
mod shell;
mod state;
mod theme;
mod titlebar;
mod tour;
mod tray;
mod updates;
mod window_ops;

/// 启动 DDNet Launcher 图形界面。
pub fn run() {
    use nsh_core::platform::Appearance;
    use nsh_platform_windows::{run_app, AppOptions, AppSource, Root};

    let root = Root::new::<app::AppRoot>(|| ());
    let options = AppOptions {
        app_id: "com.ddnet.launcher".to_string(),
        title: "DDNet Launcher".to_string(),
        size: (1280, 720),
        transparent: true,
        appearance: Appearance::Dark,
        ..AppOptions::default()
    };
    let code = run_app(AppSource::Rust(root), options);
    if code != std::process::ExitCode::SUCCESS {
        std::process::exit(1);
    }
}
