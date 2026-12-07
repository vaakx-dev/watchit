use std::sync::Mutex;
use std::time::Duration;

use serde_json::json;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::logging;
use crate::server::EmbeddedServer;

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);

pub struct Updates {
    item: MenuItem<Wry>,
    pending: Mutex<Option<Update>>,
}

impl Updates {
    pub fn new(item: MenuItem<Wry>) -> Self {
        Self {
            item,
            pending: Mutex::new(None),
        }
    }
}

pub fn spawn_checks(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if let Err(error) = check(&app).await {
                logging::log("updates", format!("update check failed: {error}"));
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

pub fn activate(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let pending = app.state::<Updates>().pending.lock().unwrap().clone();
        let result = match pending {
            Some(update) => install(&app, update).await,
            None => check(&app).await.map(|_| ()),
        };
        if let Err(error) = result {
            logging::log("updates", format!("update failed: {error}"));
        }
    });
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Option<String>, String> {
    check(&app).await.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let pending = app.state::<Updates>().pending.lock().unwrap().clone();
    let update = pending.ok_or("Check for updates first.")?;
    install(&app, update).await.map_err(|error| error.to_string())
}

async fn check(app: &AppHandle) -> anyhow::Result<Option<String>> {
    let state = app.state::<Updates>();
    let update = app.updater()?.check().await?;
    let version = update.as_ref().map(|update| update.version.clone());
    let label = match &version {
        Some(version) => format!("Install Watchit {version}"),
        None => "Watchit is up to date".to_string(),
    };
    state.item.set_text(label)?;
    *state.pending.lock().unwrap() = update;
    if let Some(version) = &version {
        emit_ui(app, "updater-available", json!({ "version": version }));
    }
    Ok(version)
}

async fn install(app: &AppHandle, update: Update) -> anyhow::Result<()> {
    app.state::<Updates>().item.set_text("Downloading update…")?;
    let progress_app = app.clone();
    let mut downloaded: u64 = 0;
    let installer = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| ((downloaded as f64 / total as f64) * 100.0).min(100.0));
                emit_ui(
                    &progress_app,
                    "updater-progress",
                    json!({ "downloaded": downloaded, "total": total, "percent": percent }),
                );
            },
            || {},
        )
        .await?;
    app.state::<EmbeddedServer>().stop().await;
    update.install(installer)?;
    Ok(())
}

fn emit_ui(app: &AppHandle, event: &str, payload: serde_json::Value) {
    if let Some(webview) = app.get_webview("ui") {
        webview.emit(event, payload).ok();
    }
}
