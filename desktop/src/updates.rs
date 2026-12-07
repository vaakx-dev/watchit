use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::task::AbortHandle;

use crate::logging;
use crate::server::EmbeddedServer;

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);
const PREFS_FILE: &str = "updater-prefs.json";
const STABLE_ENDPOINT: &str = "https://github.com/vaakx-dev/watchit/releases/latest/download/latest.json";
const NIGHTLY_ENDPOINT: &str = "https://github.com/vaakx-dev/watchit/releases/download/nightly/latest.json";
const STATE_EVENT: &str = "updater-state";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Nightly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateState {
    pub current_version: String,
    pub channel: UpdateChannel,
    pub auto_check: bool,
    pub status: UpdateStatus,
    pub available_version: Option<String>,
    pub body: Option<String>,
    pub published_at: Option<String>,
    pub progress: Option<UpdateProgress>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UpdatePrefs {
    #[serde(default)]
    channel: UpdateChannel,
    #[serde(default = "default_auto_check")]
    auto_check: bool,
    #[serde(default)]
    installed_nightly_version: Option<String>,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
            installed_nightly_version: None,
        }
    }
}

struct ReadyInstaller {
    update: Update,
    bytes: Vec<u8>,
}

struct Inner {
    base_version: String,
    prefs: UpdatePrefs,
    state: UpdateState,
    pending: Option<Update>,
    ready: Option<ReadyInstaller>,
    download_abort: Option<AbortHandle>,
}

pub struct Updates {
    prefs_path: PathBuf,
    inner: Mutex<Inner>,
}

fn default_auto_check() -> bool {
    true
}

fn endpoint_for(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::Stable => STABLE_ENDPOINT,
        UpdateChannel::Nightly => NIGHTLY_ENDPOINT,
    }
}

fn display_version(base_version: &str, prefs: &UpdatePrefs) -> String {
    match prefs.channel {
        UpdateChannel::Nightly => prefs
            .installed_nightly_version
            .clone()
            .unwrap_or_else(|| base_version.to_string()),
        UpdateChannel::Stable => base_version.to_string(),
    }
}

fn is_newer_nightly(installed: Option<&str>, remote_version: &str) -> bool {
    match installed {
        Some(current) => current != remote_version,
        None => true,
    }
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> Option<f64> {
    total
        .filter(|size| *size > 0)
        .map(|size| ((downloaded as f64 / size as f64) * 100.0).min(100.0))
}

fn load_prefs(path: &Path) -> UpdatePrefs {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_prefs(path: &Path, prefs: &UpdatePrefs) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(path, json);
    }
}

fn emit_state(app: &AppHandle, state: &UpdateState) {
    if let Some(webview) = app.get_webview("ui") {
        let _ = webview.emit(STATE_EVENT, state);
    }
}

pub fn init(app: &AppHandle) {
    let prefs_path = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(PREFS_FILE);
    let prefs = load_prefs(&prefs_path);
    let base_version = app.package_info().version.to_string();
    let state = UpdateState {
        current_version: display_version(&base_version, &prefs),
        channel: prefs.channel,
        auto_check: prefs.auto_check,
        status: UpdateStatus::Idle,
        available_version: None,
        body: None,
        published_at: None,
        progress: None,
        error: None,
    };
    app.manage(Updates {
        prefs_path,
        inner: Mutex::new(Inner {
            base_version,
            prefs,
            state,
            pending: None,
            ready: None,
            download_abort: None,
        }),
    });
}

pub fn spawn_checks(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if should_auto_check(&app) {
                if let Err(error) = check(&app).await {
                    logging::log("updates", format!("update check failed: {error}"));
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

fn should_auto_check(app: &AppHandle) -> bool {
    let updates = app.state::<Updates>();
    let inner = updates.inner.lock().unwrap();
    inner.prefs.auto_check
        && !matches!(
            inner.state.status,
            UpdateStatus::Checking | UpdateStatus::Downloading | UpdateStatus::Ready
        )
}

#[tauri::command]
pub fn get_update_state(app: AppHandle) -> UpdateState {
    app.state::<Updates>().inner.lock().unwrap().state.clone()
}

#[tauri::command]
pub fn set_update_channel(app: AppHandle, channel: UpdateChannel) -> UpdateState {
    let updates = app.state::<Updates>();
    let (prefs, state) = {
        let mut inner = updates.inner.lock().unwrap();
        if let Some(abort) = inner.download_abort.take() {
            abort.abort();
        }
        inner.prefs.channel = channel;
        inner.pending = None;
        inner.ready = None;
        inner.state.channel = channel;
        inner.state.current_version = display_version(&inner.base_version, &inner.prefs);
        inner.state.status = UpdateStatus::Idle;
        inner.state.available_version = None;
        inner.state.body = None;
        inner.state.published_at = None;
        inner.state.progress = None;
        inner.state.error = None;
        (inner.prefs.clone(), inner.state.clone())
    };
    save_prefs(&updates.prefs_path, &prefs);
    emit_state(&app, &state);
    state
}

#[tauri::command]
pub fn set_auto_check_updates(app: AppHandle, enabled: bool) -> UpdateState {
    let updates = app.state::<Updates>();
    let (prefs, state) = {
        let mut inner = updates.inner.lock().unwrap();
        inner.prefs.auto_check = enabled;
        inner.state.auto_check = enabled;
        (inner.prefs.clone(), inner.state.clone())
    };
    save_prefs(&updates.prefs_path, &prefs);
    emit_state(&app, &state);
    state
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateState, String> {
    check(&app).await.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn download_update(app: AppHandle) -> Result<UpdateState, String> {
    download(&app).await.map_err(|error| error.to_string())
}

#[tauri::command]
pub fn cancel_update_download(app: AppHandle) -> UpdateState {
    let updates = app.state::<Updates>();
    let state = {
        let mut inner = updates.inner.lock().unwrap();
        if let Some(abort) = inner.download_abort.take() {
            abort.abort();
        }
        inner.state.progress = None;
        inner.state.error = None;
        inner.state.status = if inner.ready.is_some() {
            UpdateStatus::Ready
        } else if inner.pending.is_some() {
            UpdateStatus::Available
        } else {
            UpdateStatus::Idle
        };
        inner.state.clone()
    };
    emit_state(&app, &state);
    state
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app).await.map_err(|error| error.to_string())
}

async fn check(app: &AppHandle) -> anyhow::Result<UpdateState> {
    let updates = app.state::<Updates>();
    let (channel, installed_nightly) = {
        let mut inner = updates.inner.lock().unwrap();
        if matches!(inner.state.status, UpdateStatus::Downloading) {
            return Ok(inner.state.clone());
        }
        inner.state.status = UpdateStatus::Checking;
        inner.state.error = None;
        inner.state.progress = None;
        let snapshot = inner.state.clone();
        emit_state(app, &snapshot);
        (inner.prefs.channel, inner.prefs.installed_nightly_version.clone())
    };

    let endpoint = Url::parse(endpoint_for(channel))?;
    let mut builder = app.updater_builder().endpoints(vec![endpoint])?;
    if channel == UpdateChannel::Nightly {
        builder = builder.version_comparator(move |_current, remote| {
            is_newer_nightly(installed_nightly.as_deref(), &remote.version.to_string())
        });
    }

    let result = builder.build()?.check().await;
    match result {
        Ok(Some(update)) => {
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                inner.ready = None;
                inner.state.status = UpdateStatus::Available;
                inner.state.available_version = Some(update.version.clone());
                inner.state.body = update.body.clone();
                inner.state.published_at = update.date.map(|date| date.to_string());
                inner.state.progress = None;
                inner.state.error = None;
                inner.pending = Some(update);
                inner.state.clone()
            };
            emit_state(app, &state);
            Ok(state)
        }
        Ok(None) => {
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                inner.pending = None;
                inner.ready = None;
                inner.state.status = UpdateStatus::UpToDate;
                inner.state.available_version = None;
                inner.state.body = None;
                inner.state.published_at = None;
                inner.state.progress = None;
                inner.state.error = None;
                inner.state.clone()
            };
            emit_state(app, &state);
            Ok(state)
        }
        Err(error) => {
            let message = error.to_string();
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                inner.state.status = UpdateStatus::Error;
                inner.state.error = Some(message);
                inner.state.progress = None;
                inner.state.clone()
            };
            emit_state(app, &state);
            Err(error.into())
        }
    }
}

async fn download(app: &AppHandle) -> anyhow::Result<UpdateState> {
    let updates = app.state::<Updates>();
    let (update, channel) = {
        let mut inner = updates.inner.lock().unwrap();
        if inner.ready.is_some() {
            inner.state.status = UpdateStatus::Ready;
            return Ok(inner.state.clone());
        }
        let pending = inner
            .pending
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Check for updates first."))?;
        if let Some(abort) = inner.download_abort.take() {
            abort.abort();
        }
        inner.state.status = UpdateStatus::Downloading;
        inner.state.error = None;
        inner.state.progress = Some(UpdateProgress {
            downloaded: 0,
            total: None,
            percent: Some(0.0),
        });
        let snapshot = inner.state.clone();
        emit_state(app, &snapshot);
        (pending, inner.prefs.channel)
    };

    let task_app = app.clone();
    let task_update = update.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut downloaded: u64 = 0;
        let mut last_emit = Instant::now() - PROGRESS_EMIT_INTERVAL;
        task_update
            .download(
                move |chunk, total| {
                    downloaded += chunk as u64;
                    let now = Instant::now();
                    let finished = total.is_some_and(|size| downloaded >= size);
                    if !finished && now.duration_since(last_emit) < PROGRESS_EMIT_INTERVAL {
                        return;
                    }
                    last_emit = now;
                    let progress = UpdateProgress {
                        downloaded,
                        total,
                        percent: compute_percent(downloaded, total),
                    };
                    let updates = task_app.state::<Updates>();
                    let snapshot = {
                        let mut inner = updates.inner.lock().unwrap();
                        if inner.state.status != UpdateStatus::Downloading {
                            return;
                        }
                        inner.state.progress = Some(progress);
                        inner.state.clone()
                    };
                    emit_state(&task_app, &snapshot);
                },
                || {},
            )
            .await
    });

    {
        let mut inner = updates.inner.lock().unwrap();
        inner.download_abort = Some(handle.inner().abort_handle());
    }

    match handle.await {
        Ok(Ok(bytes)) => {
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                inner.download_abort = None;
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                inner.ready = Some(ReadyInstaller { update, bytes });
                inner.state.status = UpdateStatus::Ready;
                inner.state.progress = None;
                inner.state.error = None;
                inner.state.clone()
            };
            emit_state(app, &state);
            Ok(state)
        }
        Ok(Err(error)) => {
            let message = error.to_string();
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                inner.download_abort = None;
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                inner.state.status = UpdateStatus::Error;
                inner.state.progress = None;
                inner.state.error = Some(message);
                inner.state.clone()
            };
            emit_state(app, &state);
            Err(error.into())
        }
        Err(_) => Ok(updates.inner.lock().unwrap().state.clone()),
    }
}

async fn install(app: &AppHandle) -> anyhow::Result<()> {
    let ready = {
        let updates = app.state::<Updates>();
        let mut inner = updates.inner.lock().unwrap();
        inner.ready.take()
    };

    let installer = match ready {
        Some(item) => item,
        None => {
            download(app).await?;
            let updates = app.state::<Updates>();
            let mut inner = updates.inner.lock().unwrap();
            inner
                .ready
                .take()
                .ok_or_else(|| anyhow::anyhow!("Update download was cancelled."))?
        }
    };

    {
        let updates = app.state::<Updates>();
        let mut inner = updates.inner.lock().unwrap();
        if inner.prefs.channel == UpdateChannel::Nightly {
            inner.prefs.installed_nightly_version = Some(installer.update.version.clone());
            save_prefs(&updates.prefs_path, &inner.prefs);
        }
    }

    app.state::<EmbeddedServer>().stop().await;
    installer.update.install(installer.bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_endpoint_per_channel() {
        assert_eq!(endpoint_for(UpdateChannel::Stable), STABLE_ENDPOINT);
        assert_eq!(endpoint_for(UpdateChannel::Nightly), NIGHTLY_ENDPOINT);
    }

    #[test]
    fn compares_nightly_versions_against_installed() {
        assert!(is_newer_nightly(None, "0.4.0-nightly.202612071200.abc1234"));
        assert!(!is_newer_nightly(
            Some("0.4.0-nightly.202612071200.abc1234"),
            "0.4.0-nightly.202612071200.abc1234"
        ));
        assert!(is_newer_nightly(
            Some("0.4.0-nightly.202612071200.abc1234"),
            "0.4.0-nightly.202612071500.def5678"
        ));
    }

    #[test]
    fn clamps_download_percent() {
        assert_eq!(compute_percent(0, None), None);
        assert_eq!(compute_percent(100, Some(0)), None);
        assert_eq!(compute_percent(50, Some(200)), Some(25.0));
        assert_eq!(compute_percent(250, Some(200)), Some(100.0));
    }

    #[test]
    fn persists_and_reloads_prefs() {
        let dir = std::env::temp_dir().join(format!("watchit-updater-test-{}", std::process::id()));
        let path = dir.join(PREFS_FILE);
        let prefs = UpdatePrefs {
            channel: UpdateChannel::Nightly,
            auto_check: false,
            installed_nightly_version: Some("0.4.0-nightly.202612071200.abc1234".into()),
        };
        save_prefs(&path, &prefs);
        assert_eq!(load_prefs(&path), prefs);
        let _ = fs::remove_dir_all(&dir);
    }
}
