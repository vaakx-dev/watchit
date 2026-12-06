pub mod snap_button;
pub mod system_menu;

use tauri::Window;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
    DwmSetWindowAttribute,
};

fn set_attribute<T>(window: &Window, attribute: DWMWINDOWATTRIBUTE, value: T) {
    let Ok(hwnd) = window.hwnd() else { return };
    let _ = unsafe { DwmSetWindowAttribute(HWND(hwnd.0), attribute, (&raw const value).cast(), size_of_val(&value) as u32) };
}

pub fn fit_frame(window: &Window, fullscreen: bool) {
    let (corners, border) = if fullscreen {
        (DWMWCP_DONOTROUND, DWMWA_COLOR_NONE)
    } else {
        (DWMWCP_ROUND, DWMWA_COLOR_DEFAULT)
    };
    set_attribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, corners);
    set_attribute(window, DWMWA_BORDER_COLOR, border);
}

pub fn attach(window: &Window) -> anyhow::Result<()> {
    window.set_resizable(true)?;
    fit_frame(window, false);
    snap_button::create(window)
}
