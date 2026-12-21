//! nsh 纯 Rust 桌面界面。

mod app;
mod backend_bridge;
mod clients;
mod dialogs;
mod fatal;
mod home;
mod icons;
mod locate;
mod onboarding;
mod settings;
mod shell;
mod state;
mod theme;
mod titlebar;
mod tour;
mod updates;
mod window_ops;

/// 启动 DDNet Manager 图形界面。
pub fn run() {
    use nsh_core::platform::Appearance;
    use nsh_platform_windows::{run_app, AppOptions, AppSource, Root};

    let root = Root::new::<app::AppRoot>(|| ());
    let options = AppOptions {
        app_id: "com.ddnet.manager".to_string(),
        title: "DDNet Manager".to_string(),
        size: (1280, 720),
        transparent: false,
        appearance: Appearance::Dark,
        ..AppOptions::default()
    };
    let code = run_app(AppSource::Rust(root), options);
    if code != std::process::ExitCode::SUCCESS {
        std::process::exit(1);
    }
}
