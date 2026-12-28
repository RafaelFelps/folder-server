#![windows_subsystem = "windows"] // no console window

mod app;
mod config;
mod firewall;
mod network;
mod page;
mod server;
mod ui;

use dioxus::desktop::tao::window::Icon;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use dioxus::prelude::*;

const APP_NAME: &str = "Folder Server";

fn main() {
    let icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(980.0, 660.0))
        .with_min_inner_size(LogicalSize::new(800.0, 480.0));
    let mut config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_disable_context_menu(true)
        .with_custom_head(format!("<style>{}</style>", ui::STYLESHEET));
    // By default WebView2 keeps its data next to the executable. `uninstall.ps1` removes this folder.
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        config = config.with_data_directory(std::path::PathBuf::from(base).join(APP_NAME));
    }
    LaunchBuilder::desktop().with_cfg(config).launch(app::App);
}
