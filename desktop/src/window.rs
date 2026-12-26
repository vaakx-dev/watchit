use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::json;
use tauri::webview::WebviewBuilder;
use tauri::window::{Color, WindowBuilder};
use tauri::{AppHandle, DragDropEvent, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, Window, WindowEvent};

use crate::file_drop::{self, DropKind};
use crate::media_controls::MediaControls;
use crate::player::Player;
use crate::taskbar::Taskbar;
use crate::window_state::{self, StateSaver};
use crate::{fullscreen, logging, title_bar, tray};

const MAIN: &str = "main";
const UI: &str = "ui";

struct LaunchArgsState {
    ready: bool,
    pending: Vec<String>,
}

pub struct LaunchArgsBuffer {
    state: Mutex<LaunchArgsState>,
}

impl LaunchArgsBuffer {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(LaunchArgsState {
                ready: false,
                pending: Vec::new(),
            }),
        }
    }

    pub fn push_if_not_ready(&self, args: &[String]) -> bool {
        let targets = file_drop::classify_cli_args(args);
        let mut state = self.state.lock().unwrap();
        if state.ready {
            return false;
        }
        state.pending.extend(targets.urls);
        state
            .pending
            .extend(targets.files.into_iter().map(|path| path.to_string_lossy().into_owned()));
        true
    }

    pub fn take_all(&self) -> Vec<String> {
        let mut state = self.state.lock().unwrap();
        state.ready = true;
        std::mem::take(&mut state.pending)
    }
}

#[tauri::command]
pub fn take_pending_launch_args(buffer: State<LaunchArgsBuffer>) -> Vec<String> {
    buffer.take_all()
}

pub fn create(app: &AppHandle, port: u16, hidden: bool) -> anyhow::Result<()> {
    let saver = StateSaver::new(app);
    let saved = saver.load();
    app.manage(saver);
    app.manage(LaunchArgsBuffer::new());

    let window = WindowBuilder::new(app, MAIN)
        .title("Watchit")
        .inner_size(1280.0, 720.0)
        .min_inner_size(500.0, 360.0)
        .decorations(false)
        .center()
        .visible(false)
        .background_color(Color(0, 0, 0, 255))
        .build()?;

    if let Some(state) = saved {
        window_state::restore(&window, state);
    }
    if !hidden {
        window.show()?;
    }

    let wid = window.hwnd()?.0 as isize;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let url = WebviewUrl::External(format!("http://127.0.0.1:{port}").parse()?);
    let mut ui = WebviewBuilder::new(UI, url).transparent(true).auto_resize();
    if let Some(dir) = std::env::var_os("WATCHIT_DATA_DIR") {
        ui = ui.data_directory(PathBuf::from(dir).join("webview"));
    }
    let webview = window.add_child(ui, LogicalPosition::new(0.0, 0.0), LogicalSize::new(size.width, size.height))?;
    title_bar::attach(&window)?;
    app.manage(Taskbar::start());
    app.manage(MediaControls::start(app.clone(), wid));
    app.manage(Player::new(app.clone(), webview, wid, !hidden));
    Ok(())
}

pub fn show(app: &AppHandle) {
    let Some(window) = app.get_window(MAIN) else {
        return;
    };
    window.show().ok();
    window.unminimize().ok();
    window.set_focus().ok();
    if let Some(player) = app.try_state::<Player>() {
        player.notify_window_visible(true);
    }
}

pub fn forward_launch_args(app: &AppHandle, args: &[String]) {
    if let Some(buffer) = app.try_state::<LaunchArgsBuffer>()
        && buffer.push_if_not_ready(args)
    {
        return;
    }
    let targets = file_drop::classify_cli_args(args);
    for url in targets.urls {
        emit_to_ui(app, "desktop-open-url", json!({ "url": url }));
    }
    if !targets.files.is_empty() {
        handle_dropped_paths(app, &targets.files);
    }
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    let app = window.app_handle();
    match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            if let Some(state) = window_state::capture(window)
                && let Some(saver) = app.try_state::<StateSaver>()
            {
                saver.schedule(app, state);
            }
            if let Some(player) = app.try_state::<Player>() {
                player.notify_display_change();
            }
        }
        WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
            handle_dropped_paths(app, paths);
        }
        WindowEvent::CloseRequested { api, .. } => {
            if let Some(state) = window_state::capture(window)
                && let Some(saver) = app.try_state::<StateSaver>()
            {
                saver.schedule(app, state);
                saver.flush();
            }
            if tray::close_to_tray_enabled(app) {
                api.prevent_close();
                fullscreen::exit_if_active(window);
                window.hide().ok();
                if let Some(player) = app.try_state::<Player>() {
                    player.pause();
                    player.notify_window_visible(false);
                }
            } else {
                api.prevent_close();
                app.exit(0);
            }
        }
        _ => {}
    }
}

fn handle_dropped_paths(app: &AppHandle, paths: &[PathBuf]) {
    if let Some(player) = app.try_state::<Player>()
        && player.is_active()
    {
        for path in paths {
            if file_drop::classify_path(path) == DropKind::Subtitle
                && let Err(error) = player.add_subtitle(path)
            {
                logging::log("drop", format!("cannot add subtitle {}: {error}", path.display()));
            }
        }
    }
    let payload = file_drop::build_drop_payload(paths);
    emit_to_ui(app, "desktop-file-drop", json!(payload));
}

fn emit_to_ui(app: &AppHandle, event: &str, payload: serde_json::Value) {
    if let Some(webview) = app.get_webview(UI) {
        webview.emit(event, payload).ok();
    }
}
