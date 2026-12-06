use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Window;

use crate::title_bar;

static RESTORE_MAXIMIZED: AtomicBool = AtomicBool::new(false);

fn apply(window: &Window, fullscreen: bool) -> anyhow::Result<()> {
    if fullscreen == window.is_fullscreen()? {
        return Ok(());
    }
    if fullscreen {
        let maximized = window.is_maximized()?;
        RESTORE_MAXIMIZED.store(maximized, Ordering::Relaxed);
        if maximized {
            window.unmaximize()?;
        }
        window.set_fullscreen(true)?;
    } else {
        window.set_fullscreen(false)?;
        if RESTORE_MAXIMIZED.swap(false, Ordering::Relaxed) {
            window.maximize()?;
        }
    }
    title_bar::fit_frame(window, fullscreen);
    Ok(())
}

#[tauri::command]
pub fn set_fullscreen(window: Window, fullscreen: bool) -> Result<(), String> {
    apply(&window, fullscreen).map_err(|error| error.to_string())
}
