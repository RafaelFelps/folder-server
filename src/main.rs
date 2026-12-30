#![windows_subsystem = "windows"] // no console window

mod app;
mod config;
#[cfg(windows)]
mod firewall;
#[cfg(not(windows))]
#[path = "firewall_linux.rs"]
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
    #[cfg(not(windows))]
    prepare_webkit();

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
    // By default WebView2 keeps its data in a folder named after the executable, next to it.
    if let Some(dir) = config::webview_dir() {
        config = config.with_data_directory(dir);
    }
    LaunchBuilder::desktop().with_cfg(config).launch(app::App);
}

/// WebKitGTK is configured through the environment.
#[cfg(not(windows))]
fn prepare_webkit() {
    let mut vars: Vec<(&str, std::path::PathBuf)> = Vec::new();
    // With some graphics drivers, NVIDIA's above all, it shows an empty window when it shares
    // frames through DMA-BUF. This window does not need that speed.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        vars.push(("WEBKIT_DISABLE_DMABUF_RENDERER", "1".into()));
    }
    // Its cache ignores the data directory chosen for the window.
    if let Some(dir) = config::portable_dir() {
        vars.push(("XDG_CACHE_HOME", dir.join("cache")));
        vars.push(("XDG_DATA_HOME", dir.join("share")));
    }
    for (name, value) in vars {
        // SAFETY: called at the start of main, before any other thread exists.
        unsafe { std::env::set_var(name, value) };
    }
}
