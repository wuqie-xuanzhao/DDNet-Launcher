#![cfg_attr(windows, windows_subsystem = "windows")]

//! DDNet Launcher 启动入口：装配 nsh 纯 Rust 界面。

fn main() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .try_init();
    ddnet_launcher::ui::run();
}
