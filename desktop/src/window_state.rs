use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Window};

use crate::logging;

const STATE_FILE: &str = "window-state.json";
const DEBOUNCE_MS: u64 = 400;
const MIN_WIDTH: u32 = 500;
const MIN_HEIGHT: u32 = 360;
const MIN_VISIBLE_OVERLAP_X: i32 = 100;
const MIN_VISIBLE_OVERLAP_Y: i32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub struct StateSaver {
    path: PathBuf,
    generation: AtomicU64,
    pending: Mutex<Option<WindowState>>,
}

impl StateSaver {
    pub fn new(app: &AppHandle) -> Self {
        let path = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(STATE_FILE);
        Self {
            path,
            generation: AtomicU64::new(0),
            pending: Mutex::new(None),
        }
    }

    pub fn load(&self) -> Option<WindowState> {
        let raw = fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn schedule(&self, app: &AppHandle, state: WindowState) {
        *self.pending.lock().unwrap() = Some(state);
        let ticket = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
            if let Some(saver) = app.try_state::<StateSaver>()
                && saver.generation.load(Ordering::Relaxed) == ticket
            {
                saver.flush();
            }
        });
    }

    pub fn flush(&self) {
        let state = *self.pending.lock().unwrap();
        let Some(state) = state else {
            return;
        };
        if let Err(error) = write_state(&self.path, state) {
            logging::log("window-state", format!("cannot save window state: {error}"));
        }
    }
}

fn write_state(path: &PathBuf, state: WindowState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(&state).unwrap_or_default();
    fs::write(path, json)
}

pub fn capture(window: &Window) -> Option<WindowState> {
    if window.is_minimized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
        return None;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let pos = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    if size.width < MIN_WIDTH || size.height < MIN_HEIGHT {
        return None;
    }
    Some(WindowState {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        maximized,
    })
}

pub fn restore(window: &Window, saved: WindowState) {
    let monitors: Vec<MonitorRect> = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|monitor| {
            let pos = monitor.position();
            let size = monitor.size();
            MonitorRect {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            }
        })
        .collect();
    let Some(fitted) = fit_to_monitors(saved, &monitors) else {
        return;
    };
    let _ = window.set_size(PhysicalSize::new(fitted.width, fitted.height));
    let _ = window.set_position(PhysicalPosition::new(fitted.x, fitted.y));
    if fitted.maximized {
        let _ = window.maximize();
    }
}

pub fn fit_to_monitors(state: WindowState, monitors: &[MonitorRect]) -> Option<WindowState> {
    if monitors.is_empty() {
        return None;
    }
    let width = state.width.max(MIN_WIDTH);
    let height = state.height.max(MIN_HEIGHT);
    let target = monitors.iter().copied().max_by_key(|monitor| {
        overlap_area(state.x, state.y, width as i32, height as i32, *monitor)
    })?;
    if !has_usable_overlap(state.x, state.y, width as i32, height as i32, target) {
        return None;
    }
    let clamped_width = (width as i32).min(target.width.max(MIN_WIDTH as i32)) as u32;
    let clamped_height = (height as i32).min(target.height.max(MIN_HEIGHT as i32)) as u32;
    let max_x = target.x + target.width - MIN_VISIBLE_OVERLAP_X;
    let min_x = target.x - (clamped_width as i32) + MIN_VISIBLE_OVERLAP_X;
    let max_y = target.y + target.height - MIN_VISIBLE_OVERLAP_Y;
    let x = state.x.clamp(min_x, max_x);
    let y = state.y.clamp(target.y, max_y);
    Some(WindowState {
        x,
        y,
        width: clamped_width,
        height: clamped_height,
        maximized: state.maximized,
    })
}

fn overlap_area(x: i32, y: i32, width: i32, height: i32, monitor: MonitorRect) -> i64 {
    let dx = (x + width).min(monitor.x + monitor.width) - x.max(monitor.x);
    let dy = (y + height).min(monitor.y + monitor.height) - y.max(monitor.y);
    if dx <= 0 || dy <= 0 {
        return 0;
    }
    i64::from(dx) * i64::from(dy)
}

fn has_usable_overlap(x: i32, y: i32, width: i32, height: i32, monitor: MonitorRect) -> bool {
    let dx = (x + width).min(monitor.x + monitor.width) - x.max(monitor.x);
    let dy = (y + height).min(monitor.y + monitor.height) - y.max(monitor.y);
    dx >= MIN_VISIBLE_OVERLAP_X && dy >= MIN_VISIBLE_OVERLAP_Y
}

#[cfg(test)]
mod tests {
    use super::{MonitorRect, WindowState, fit_to_monitors};

    const PRIMARY: MonitorRect = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    const SECONDARY: MonitorRect = MonitorRect {
        x: 1920,
        y: 0,
        width: 2560,
        height: 1440,
    };

    #[test]
    fn preserves_valid_window_on_primary_monitor() {
        let saved = WindowState {
            x: 200,
            y: 120,
            width: 1280,
            height: 720,
            maximized: false,
        };
        assert_eq!(fit_to_monitors(saved, &[PRIMARY]), Some(saved));
    }

    #[test]
    fn rejects_window_on_disconnected_secondary_monitor() {
        let saved = WindowState {
            x: 2200,
            y: 100,
            width: 1280,
            height: 720,
            maximized: false,
        };
        assert_eq!(fit_to_monitors(saved, &[PRIMARY]), None);
    }

    #[test]
    fn preserves_window_when_secondary_monitor_is_connected() {
        let saved = WindowState {
            x: 2200,
            y: 100,
            width: 1600,
            height: 900,
            maximized: true,
        };
        assert_eq!(fit_to_monitors(saved, &[PRIMARY, SECONDARY]), Some(saved));
    }

    #[test]
    fn clamps_oversized_window_to_monitor_dimensions() {
        let saved = WindowState {
            x: 0,
            y: 0,
            width: 3840,
            height: 2160,
            maximized: false,
        };
        let fitted = fit_to_monitors(saved, &[PRIMARY]).unwrap();
        assert_eq!(fitted.width, 1920);
        assert_eq!(fitted.height, 1080);
    }

    #[test]
    fn rejects_window_with_negative_top_offscreen_beyond_overlap() {
        let saved = WindowState {
            x: 100,
            y: -900,
            width: 1280,
            height: 720,
            maximized: false,
        };
        assert_eq!(fit_to_monitors(saved, &[PRIMARY]), None);
    }
}
