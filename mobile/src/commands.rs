use tauri::{AppHandle, Manager, Url};

use crate::server::{Store, display_url, parse_url};

const MAIN_WINDOW: &str = "main";

#[cfg(target_os = "android")]
const LOCAL_APP_URL: &str = "http://tauri.localhost/";

#[cfg(not(target_os = "android"))]
const LOCAL_APP_URL: &str = "tauri://localhost/";

fn store(app: &AppHandle) -> Result<Store, String> {
    let dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
    Ok(Store::new(&dir))
}

fn navigate(app: &AppHandle, url: Url) -> Result<(), String> {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return Ok(());
    };
    window.navigate(url).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn server_url(app: AppHandle) -> Result<Option<String>, String> {
    let url = store(&app)?.load().map(|u| display_url(&u));
    Ok(url)
}

#[tauri::command]
pub fn set_server_url(app: AppHandle, url: String) -> Result<String, String> {
    let parsed = parse_url(&url)?;
    store(&app)?.save(&parsed)?;
    navigate(&app, parsed.clone())?;
    Ok(display_url(&parsed))
}

#[tauri::command]
pub fn clear_server_url(app: AppHandle) -> Result<(), String> {
    store(&app)?.clear()?;
    let fallback = Url::parse(LOCAL_APP_URL).map_err(|err| err.to_string())?;
    navigate(&app, fallback)
}
