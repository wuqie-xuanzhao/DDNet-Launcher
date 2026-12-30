#![cfg_attr(windows, windows_subsystem = "windows")]

//! DDNet Launcher 启动入口：装配 nsh 纯 Rust 界面。

fn main() {
    if ddnet_launcher::app_update::run_helper_if_requested() {
        return;
    }
    ddnet_launcher::logging::init();
    ddnet_launcher::ui::run();
}
