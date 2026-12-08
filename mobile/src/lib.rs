pub mod android;
pub mod background;
pub mod embedded;
pub mod network;
pub mod player;
pub mod system;
pub mod updater;

use tauri::window::Color;
use tauri::{App, Url, WebviewUrl, WebviewWindowBuilder};

const MAIN_WINDOW: &str = "main";

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    android::set_app_handle(handle.clone());
    let port = embedded::start(&handle)?;
    network::start_monitor();
    let url = Url::parse(&embedded::local_url(port))?;
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(url))
        .background_color(Color(0, 0, 0, 255))
        .build()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            updater::check_android_update,
            updater::install_android_update,
            player::native_player_load,
            player::native_player_play,
            player::native_player_pause,
            player::native_player_seek,
            player::native_player_set_speed,
            player::native_player_set_resize_mode,
            player::native_player_set_subtitle_style,
            player::native_player_set_subtitle,
            player::native_player_set_audio,
            player::native_player_stop,
            player::native_player_enter_pip,
            player::native_player_state,
            system::native_set_orientation_lock,
            system::native_set_brightness,
            system::native_get_brightness,
            system::native_set_volume,
            system::native_get_volume,
            system::native_storage_info,
            system::native_haptic,
            system::native_get_permissions,
            system::native_request_permission,
            system::native_open_app_settings,
            background::set_background_activity,
        ])
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("error building watchit mobile")
        .run(embedded::on_run_event);
}
