use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use tauri::{Emitter, Window};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetParent, HTMAXBUTTON, HWND_TOP, IDC_ARROW, IsZoomed, LoadCursorW, RegisterClassExW,
    SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WINDOW_EX_STYLE,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_WINDOWPOSCHANGED, WNDCLASSEXW,
    WS_CHILD, WS_CLIPSIBLINGS, WindowFromPoint,
};
use windows::core::w;

const EVENT: &str = "maximize-button";

static WINDOW: OnceLock<Window> = OnceLock::new();
static BUTTON: AtomicIsize = AtomicIsize::new(0);
static VISIBLE: AtomicBool = AtomicBool::new(false);
static HOVERED: AtomicBool = AtomicBool::new(false);
static PLACEMENT: Mutex<Option<Placement>> = Mutex::new(None);

#[derive(Deserialize)]
pub struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn resolve_placement(area: Option<Area>) -> Option<Placement> {
    let area = area?;
    let width = area.width.round() as i32;
    let height = area.height.round() as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(Placement {
        x: area.x.round() as i32,
        y: area.y.round() as i32,
        width,
        height,
    })
}

fn emit(state: &str) {
    if let Some(window) = WINDOW.get() {
        window.emit(EVENT, state).ok();
    }
}

fn cursor_over(button: HWND) -> bool {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    unsafe { WindowFromPoint(point) == button }
}

fn sync_hover(button: HWND) {
    if !VISIBLE.load(Ordering::Relaxed) {
        return;
    }
    if cursor_over(button) {
        if !HOVERED.swap(true, Ordering::Relaxed) {
            track_leave(button);
            emit("hover");
        }
        return;
    }
    if HOVERED.swap(false, Ordering::Relaxed) {
        emit("leave");
    }
}

fn toggle_maximized(button: HWND) {
    let (Some(window), Ok(parent)) = (WINDOW.get(), unsafe { GetParent(button) }) else {
        return;
    };
    let toggled = if unsafe { IsZoomed(parent) }.as_bool() {
        window.unmaximize()
    } else {
        window.maximize()
    };
    if let Err(error) = toggled {
        eprintln!("title bar: cannot toggle maximize: {error}");
    }
}

fn track_leave(button: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE | TME_NONCLIENT,
        hwndTrack: button,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&mut track) }.ok();
}

unsafe extern "system" fn procedure(button: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => return LRESULT(HTMAXBUTTON as isize),
        WM_NCMOUSEMOVE if VISIBLE.load(Ordering::Relaxed) && !HOVERED.swap(true, Ordering::Relaxed) => {
            track_leave(button);
            emit("hover");
        }
        WM_NCMOUSELEAVE if HOVERED.swap(false, Ordering::Relaxed) => {
            emit("leave");
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if VISIBLE.load(Ordering::Relaxed) => {
            if !HOVERED.swap(true, Ordering::Relaxed) {
                track_leave(button);
            }
            emit("press");
            return LRESULT(0);
        }
        WM_NCLBUTTONUP if VISIBLE.load(Ordering::Relaxed) => {
            if HOVERED.load(Ordering::Relaxed) {
                emit("hover");
            }
            toggle_maximized(button);
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGED => {
            sync_hover(button);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(button, message, wparam, lparam) }
}

pub fn create(window: &Window) -> anyhow::Result<()> {
    let parent = HWND(window.hwnd()?.0);
    let instance = unsafe { GetModuleHandleW(None)? }.into();
    let class_name = w!("WatchitMaximizeButton");
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&class) };
    let button = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            None,
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            Some(instance),
            None,
        )?
    };
    BUTTON.store(button.0 as isize, Ordering::Relaxed);
    WINDOW.set(window.clone()).ok();
    Ok(())
}

#[tauri::command]
pub fn maximize_button_area(area: Option<Area>) -> Result<(), String> {
    let button = HWND(BUTTON.load(Ordering::Relaxed) as _);
    if button.0.is_null() {
        return Ok(());
    }
    let next = resolve_placement(area);
    {
        let mut current = PLACEMENT.lock().unwrap();
        if *current == next {
            return Ok(());
        }
        *current = next;
    }
    let flags = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE;
    let placed = match next {
        Some(rect) => {
            VISIBLE.store(true, Ordering::Relaxed);
            unsafe {
                SetWindowPos(
                    button,
                    Some(HWND_TOP),
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    flags | SWP_SHOWWINDOW,
                )
            }
        }
        None => {
            VISIBLE.store(false, Ordering::Relaxed);
            if HOVERED.swap(false, Ordering::Relaxed) {
                emit("leave");
            }
            let hide = flags | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
            unsafe { SetWindowPos(button, None, 0, 0, 0, 0, hide) }
        }
    };
    placed.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Area, Placement, resolve_placement};

    #[test]
    fn resolves_rounded_positive_areas_and_treats_empty_areas_as_hidden() {
        assert_eq!(resolve_placement(None), None);
        assert_eq!(
            resolve_placement(Some(Area {
                x: 10.4,
                y: 0.0,
                width: 0.0,
                height: 48.0,
            })),
            None
        );
        assert_eq!(
            resolve_placement(Some(Area {
                x: 1188.6,
                y: 0.2,
                width: 45.6,
                height: 47.7,
            })),
            Some(Placement {
                x: 1189,
                y: 0,
                width: 46,
                height: 48,
            })
        );
    }
}
