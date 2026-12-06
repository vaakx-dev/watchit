mod commands;
pub mod server;
pub mod updater;

use std::path::PathBuf;

use tauri::window::Color;
use tauri::{App, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::server::Store;

const MAIN_WINDOW: &str = "main";

fn initial_target(app: &App) -> WebviewUrl {
    let saved = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|dir| Store::new(&dir).load());
    match saved {
        Some(url) => WebviewUrl::External(url),
        None => WebviewUrl::App(PathBuf::from("index.html")),
    }
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let target = initial_target(app);
    WebviewWindowBuilder::new(app, MAIN_WINDOW, target)
        .background_color(Color(0, 0, 0, 255))
        .build()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::server_url,
            commands::set_server_url,
            commands::clear_server_url,
            updater::check_android_update,
            updater::install_android_update,
        ])
        .setup(setup)
        .run(tauri::generate_context!())
        .expect("error running watchit mobile");
}
