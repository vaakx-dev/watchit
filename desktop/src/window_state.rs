use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Window};

use crate::{logging, storage};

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
        let path = storage::config_dir(app).join(STATE_FILE);
        Self {
            path,
            generation: AtomicU64::new(0),
            pending: Mutex::new(None),
        }
    }

    pub fn load(&self) -> Option<WindowState> {
        let loaded = storage::read_json(&self.path);
        if let Some(state) = loaded {
            *self.pending.lock().unwrap() = Some(state);
        }
        loaded
    }

    pub fn schedule(&self, app: &AppHandle, state: WindowState) {
        {
            let mut pending = self.pending.lock().unwrap();
            *pending = Some(merge_captured(*pending, state));
        }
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
        if let Err(error) = storage::write_json(&self.path, &state) {
            logging::log("window-state", format!("cannot save window state: {error}"));
        }
    }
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

fn merge_captured(previous: Option<WindowState>, captured: WindowState) -> WindowState {
    if !captured.maximized {
        return captured;
    }
    match previous {
        Some(prev) => WindowState {
            maximized: true,
            ..prev
        },
        None => captured,
    }
}

pub fn fit_to_monitors(state: WindowState, monitors: &[MonitorRect]) -> Option<WindowState> {
    if monitors.is_empty() {
        return None;
    }
    let width = state.width.max(MIN_WIDTH);
    let height = state.height.max(MIN_HEIGHT);
    let target = monitors
        .iter()
        .copied()
        .max_by_key(|monitor| overlap_area(state.x, state.y, width, height, *monitor))?;
    if !has_usable_overlap(state.x, state.y, width, height, target) {
        return None;
    }
    let max_width = i64::from(target.width).max(i64::from(MIN_WIDTH));
    let max_height = i64::from(target.height).max(i64::from(MIN_HEIGHT));
    let clamped_width = i64::from(width).min(max_width) as u32;
    let clamped_height = i64::from(height).min(max_height) as u32;
    let max_x = i64::from(target.x) + i64::from(target.width) - i64::from(MIN_VISIBLE_OVERLAP_X);
    let min_x = i64::from(target.x) - i64::from(clamped_width) + i64::from(MIN_VISIBLE_OVERLAP_X);
    let max_y = i64::from(target.y) + i64::from(target.height) - i64::from(MIN_VISIBLE_OVERLAP_Y);
    let x = i64::from(state.x).clamp(min_x, max_x) as i32;
    let y = i64::from(state.y).clamp(i64::from(target.y), max_y) as i32;
    Some(WindowState {
        x,
        y,
        width: clamped_width,
        height: clamped_height,
        maximized: state.maximized,
    })
}

fn overlap_dims(x: i32, y: i32, width: u32, height: u32, monitor: MonitorRect) -> (i64, i64) {
    let x0 = i64::from(x);
    let y0 = i64::from(y);
    let x1 = x0.saturating_add(i64::from(width));
    let y1 = y0.saturating_add(i64::from(height));
    let mx0 = i64::from(monitor.x);
    let my0 = i64::from(monitor.y);
    let mx1 = mx0.saturating_add(i64::from(monitor.width));
    let my1 = my0.saturating_add(i64::from(monitor.height));
    let dx = x1.min(mx1).saturating_sub(x0.max(mx0));
    let dy = y1.min(my1).saturating_sub(y0.max(my0));
    (dx, dy)
}

fn overlap_area(x: i32, y: i32, width: u32, height: u32, monitor: MonitorRect) -> i64 {
    let (dx, dy) = overlap_dims(x, y, width, height, monitor);
    if dx <= 0 || dy <= 0 {
        return 0;
    }
    dx.saturating_mul(dy)
}

fn has_usable_overlap(x: i32, y: i32, width: u32, height: u32, monitor: MonitorRect) -> bool {
    let (dx, dy) = overlap_dims(x, y, width, height, monitor);
    dx >= i64::from(MIN_VISIBLE_OVERLAP_X) && dy >= i64::from(MIN_VISIBLE_OVERLAP_Y)
}

#[cfg(test)]
mod tests {
    use super::{MonitorRect, WindowState, fit_to_monitors, merge_captured};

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

    #[test]
    fn handles_extreme_coordinates_without_overflow_and_preserves_normal_bounds_when_maximized() {
        let extreme = WindowState {
            x: i32::MAX - 10,
            y: i32::MAX - 10,
            width: u32::MAX,
            height: u32::MAX,
            maximized: false,
        };
        assert_eq!(fit_to_monitors(extreme, &[PRIMARY]), None);

        let normal = WindowState {
            x: 240,
            y: 120,
            width: 1280,
            height: 720,
            maximized: false,
        };
        let maximized = WindowState {
            x: -8,
            y: -8,
            width: 1920,
            height: 1080,
            maximized: true,
        };
        let merged = merge_captured(Some(normal), maximized);
        assert_eq!(
            merged,
            WindowState {
                x: 240,
                y: 120,
                width: 1280,
                height: 720,
                maximized: true,
            }
        );
    }
}
