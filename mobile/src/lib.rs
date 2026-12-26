pub mod android;
#[cfg(target_os = "android")]
mod background;
pub mod embedded;
pub mod network;
pub mod player;
pub mod system;
pub mod updater;

use tauri::webview::PageLoadEvent;
use tauri::window::Color;
use tauri::{App, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const MAIN_WINDOW: &str = "main";
const PAGE_BG: Color = Color(0x14, 0x14, 0x14, 255);

#[cfg(target_os = "android")]
fn notify_page_loaded() {
    let _ = android::call_void("app.watchit.mobile.SystemBridge", "reapplyWindowInsets");
}

#[cfg(not(target_os = "android"))]
fn notify_page_loaded() {}

#[cfg(target_os = "android")]
fn init_tls() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    android::init_tls_verifier()?;
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn init_tls() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Ok(())
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    init_tls()?;
    let handle = app.handle().clone();
    android::set_app_handle(handle.clone());
    app.manage(embedded::ManagedServer::default());
    let blank = Url::parse("about:blank")?;
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(blank))
        .background_color(PAGE_BG)
        .on_page_load(|_window, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                notify_page_loaded();
            }
        })
        .build()?;
    network::start_monitor();
    embedded::launch_async(handle);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            updater::check_android_update,
            updater::download_android_update,
            updater::cancel_android_update_download,
            updater::launch_android_update,
            updater::install_android_update,
            player::native_player_load,
            player::native_player_play,
            player::native_player_pause,
            player::native_player_seek,
            player::native_player_set_speed,
            player::native_player_set_volume,
            player::native_player_set_muted,
            player::native_player_set_resize_mode,
            player::native_player_set_subtitle_style,
            player::native_player_set_controls_visible,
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
            system::take_pending_deep_link,
            system::native_take_pending_deep_link,
            system::native_is_tv,
            system::native_copy_sensitive_text,
            system::native_set_system_bars_theme,
            system::native_set_shake_to_report,
            system::native_get_shake_to_report,
            system::native_trigger_report_problem,
            system::native_get_diagnostics,
        ])
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("error building watchit mobile")
        .run(embedded::on_run_event);
}
