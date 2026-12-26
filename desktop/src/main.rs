#![windows_subsystem = "windows"]

mod autostart;
mod clipboard;
mod diagnostics;
mod file_drop;
mod fullscreen;
mod logging;
mod media_controls;
mod notifications;
mod player;
mod recovery;
mod server;
mod storage;
mod taskbar;
mod title_bar;
mod tools;
mod tray;
mod updates;
mod window;
mod window_state;

use tauri_plugin_autostart::MacosLauncher;

const HIDDEN_ARG: &str = "--hidden";

fn main() {
    let isolated = std::env::var_os("WATCHIT_DATA_DIR").is_some();
    let mut builder = tauri::Builder::default();
    if !isolated {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            window::show(app);
            window::forward_launch_args(app, &args);
        }));
    }
    builder
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![HIDDEN_ARG])))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let handle = app.handle();
            logging::init(handle);
            recovery::init(handle);
            let port = server::start(handle)?;
            let args: Vec<String> = std::env::args().collect();
            let hidden = args.iter().any(|arg| arg == HIDDEN_ARG);
            window::create(handle, port, hidden)?;
            if !isolated
                && let Err(error) = autostart::enable_on_first_run(handle)
            {
                logging::log("autostart", format!("cannot enable on first run: {error}"));
            }
            tray::create(handle)?;
            if let Err(error) = notifications::open_window_on_click(handle) {
                logging::log("notifications", format!("cannot register click handler: {error}"));
            }
            updates::init(handle);
            updates::spawn_checks(handle);
            window::forward_launch_args(handle, &args);
            Ok(())
        })
        .on_window_event(window::on_event)
        .invoke_handler(tauri::generate_handler![
            player::bridge::mpv_message,
            player::commands::mpv_set_audio_device,
            player::commands::mpv_set_aspect_ratio,
            player::commands::mpv_set_zoom_panscan,
            player::commands::mpv_frame_step,
            player::commands::mpv_set_loudness_norm,
            player::commands::mpv_screenshot,
            player::commands::mpv_add_subtitle,
            fullscreen::set_fullscreen,
            fullscreen::set_always_on_top,
            media_controls::set_media_metadata,
            taskbar::set_taskbar_progress,
            title_bar::snap_button::maximize_button_area,
            title_bar::system_menu::show_system_menu,
            updates::get_update_state,
            updates::set_update_channel,
            updates::set_auto_check_updates,
            updates::check_for_updates,
            updates::download_update,
            updates::cancel_update_download,
            updates::install_update,
            window::take_pending_launch_args,
            clipboard::copy_sensitive_text,
            diagnostics::get_diagnostics,
            diagnostics::export_problem_report,
            recovery::get_recovery_state,
            recovery::archive_recovered_session,
        ])
        .build(tauri::generate_context!())
        .expect("cannot build the Watchit app")
        .run(server::on_run_event);
}
