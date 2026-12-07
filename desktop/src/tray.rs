use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::player::Player;
use crate::updates::Updates;
use crate::{autostart, logging, updates, window};

const TRAY_ID: &str = "watchit";
const OPEN: &str = "open";
const PLAY_PAUSE: &str = "play-pause";
const CLOSE_TO_TRAY: &str = "close-to-tray";
const AUTOSTART: &str = "autostart";
const UPDATES: &str = "updates";
const QUIT: &str = "quit";
const PREFS_FILE: &str = "tray-prefs.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct TrayPrefs {
    close_to_tray: bool,
}

impl Default for TrayPrefs {
    fn default() -> Self {
        Self { close_to_tray: true }
    }
}

pub struct TrayState {
    play_pause: MenuItem<Wry>,
    tray: TrayIcon<Wry>,
    close_to_tray: AtomicBool,
    prefs_path: PathBuf,
}

pub fn create(app: &AppHandle) -> anyhow::Result<()> {
    let prefs_path = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(PREFS_FILE);
    let prefs = load_prefs(&prefs_path);

    let open = MenuItem::with_id(app, OPEN, "Open Watchit", true, None::<&str>)?;
    let play_pause = MenuItem::with_id(app, PLAY_PAUSE, "Play / Pause", false, None::<&str>)?;
    let close_to_tray_item = CheckMenuItem::with_id(app, CLOSE_TO_TRAY, "Close to tray", true, prefs.close_to_tray, None::<&str>)?;
    let start_with_windows = CheckMenuItem::with_id(app, AUTOSTART, "Start with Windows", true, autostart::is_enabled(app), None::<&str>)?;
    let check_updates = MenuItem::with_id(app, UPDATES, "Check for updates", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    let sep_media = PredefinedMenuItem::separator(app)?;
    let sep_quit = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &play_pause,
            &sep_media,
            &close_to_tray_item,
            &start_with_windows,
            &check_updates,
            &sep_quit,
            &quit,
        ],
    )?;
    app.manage(Updates::new(check_updates));

    let icon = app.default_window_icon().cloned().ok_or_else(|| anyhow::anyhow!("missing app icon"))?;
    let close_item = close_to_tray_item.clone();
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Watchit")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(on_tray_event)
        .on_menu_event(move |app, event| on_menu_event(app, &event, &start_with_windows, &close_item))
        .build(app)?;

    app.manage(TrayState {
        play_pause,
        tray,
        close_to_tray: AtomicBool::new(prefs.close_to_tray),
        prefs_path,
    });
    Ok(())
}

pub fn close_to_tray_enabled(app: &AppHandle) -> bool {
    app.try_state::<TrayState>()
        .map(|state| state.close_to_tray.load(Ordering::Relaxed))
        .unwrap_or(true)
}

pub fn set_playback_state(app: &AppHandle, playing: bool, active: bool) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let label = if playing { "Pause" } else { "Play" };
    let _ = state.play_pause.set_text(label);
    let _ = state.play_pause.set_enabled(active);
    if !active {
        let _ = state.tray.set_tooltip(Some("Watchit"));
    }
}

pub fn set_now_playing(app: &AppHandle, title: Option<&str>) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let tooltip = match title {
        Some(text) if !text.is_empty() => format!("Watchit - {text}"),
        _ => "Watchit".to_string(),
    };
    let _ = state.tray.set_tooltip(Some(tooltip));
}

fn on_tray_event(tray: &tauri::tray::TrayIcon, event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        window::show(tray.app_handle());
    }
}

fn on_menu_event(
    app: &AppHandle,
    event: &MenuEvent,
    start_with_windows: &CheckMenuItem<Wry>,
    close_to_tray_item: &CheckMenuItem<Wry>,
) {
    match event.id().as_ref() {
        OPEN => window::show(app),
        PLAY_PAUSE => {
            if let Some(player) = app.try_state::<Player>() {
                player.toggle_pause();
            }
        }
        CLOSE_TO_TRAY => toggle_close_to_tray(app, close_to_tray_item),
        AUTOSTART => toggle_autostart(app, start_with_windows),
        UPDATES => updates::activate(app),
        QUIT => app.exit(0),
        _ => {}
    }
}

fn toggle_close_to_tray(app: &AppHandle, item: &CheckMenuItem<Wry>) {
    let wanted = item.is_checked().unwrap_or(true);
    if let Some(state) = app.try_state::<TrayState>() {
        state.close_to_tray.store(wanted, Ordering::Relaxed);
        save_prefs(&state.prefs_path, TrayPrefs { close_to_tray: wanted });
    }
}

fn toggle_autostart(app: &AppHandle, item: &CheckMenuItem<Wry>) {
    let wanted = item.is_checked().unwrap_or(false);
    if let Err(error) = autostart::set_enabled(app, wanted) {
        logging::log("autostart", format!("{error}"));
    }
    item.set_checked(autostart::is_enabled(app)).ok();
}

fn load_prefs(path: &PathBuf) -> TrayPrefs {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_prefs(path: &PathBuf, prefs: TrayPrefs) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&prefs) {
        let _ = fs::write(path, json);
    }
}
