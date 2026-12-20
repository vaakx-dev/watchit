use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::task::AbortHandle;

use crate::{logging, server, storage};

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);
const PREFS_FILE: &str = "updater-prefs.json";
const INSTALL_ERROR_FILE: &str = "update-install-error.txt";
const PART_FILE_NAME: &str = "watchit-update.part";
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
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
        }
    }
}

struct ReadyInstaller {
    update: Update,
    part_path: PathBuf,
}

struct Inner {
    prefs: UpdatePrefs,
    state: UpdateState,
    pending: Option<Update>,
    ready: Option<ReadyInstaller>,
    download_abort: Option<AbortHandle>,
}

pub struct Updates {
    prefs_path: PathBuf,
    install_error_path: PathBuf,
    part_path: PathBuf,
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

fn is_update_available(channel: UpdateChannel, current_version: &str, remote_version: &str) -> bool {
    match channel {
        UpdateChannel::Stable => watchit_server::about::is_newer_stable(current_version, remote_version),
        UpdateChannel::Nightly => watchit_server::about::is_newer_nightly(current_version, remote_version),
    }
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> Option<f64> {
    total
        .filter(|size| *size > 0)
        .map(|size| ((downloaded as f64 / size as f64) * 100.0).min(100.0))
}

fn extract_expected_sha256(body: Option<&str>) -> Option<String> {
    let text = body?;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("sha256:") {
            let candidate = line[pos + 7..].trim();
            let hex_part: String = candidate.chars().take_while(|ch| ch.is_ascii_hexdigit()).collect();
            if hex_part.len() == 64 {
                return Some(hex_part.to_ascii_lowercase());
            }
        }
    }
    None
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn load_prefs(path: &Path) -> UpdatePrefs {
    storage::read_json(path).unwrap_or_default()
}

fn save_prefs(path: &Path, prefs: &UpdatePrefs) {
    if let Err(error) = storage::write_json(path, prefs) {
        logging::log("updates", format!("cannot save updater prefs: {error}"));
    }
}

fn consume_persisted_error(path: &Path) -> Option<String> {
    let message = fs::read_to_string(path).ok().map(|text| text.trim().to_string());
    let _ = fs::remove_file(path);
    message.filter(|text| !text.is_empty())
}

fn persist_install_error(path: &Path, message: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, message);
}

fn emit_state(app: &AppHandle, state: &UpdateState) {
    if let Some(webview) = app.get_webview("ui") {
        let _ = webview.emit(STATE_EVENT, state);
    }
}

pub fn init(app: &AppHandle) {
    let config_dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    let prefs_path = config_dir.join(PREFS_FILE);
    let install_error_path = config_dir.join(INSTALL_ERROR_FILE);
    let part_path = data_dir.join("updates").join(PART_FILE_NAME);
    let _ = fs::remove_file(&part_path);

    let prefs = load_prefs(&prefs_path);
    let previous_error = consume_persisted_error(&install_error_path);
    let status = if previous_error.is_some() {
        UpdateStatus::Error
    } else {
        UpdateStatus::Idle
    };
    let state = UpdateState {
        current_version: watchit_server::about::version().to_string(),
        channel: prefs.channel,
        auto_check: prefs.auto_check,
        status,
        available_version: None,
        body: None,
        published_at: None,
        progress: None,
        error: previous_error,
    };
    app.manage(Updates {
        prefs_path,
        install_error_path,
        part_path,
        inner: Mutex::new(Inner {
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
            if should_auto_check(&app)
                && let Err(error) = check(&app).await
            {
                logging::log("updates", format!("update check failed: {error}"));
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
        if let Some(ready) = inner.ready.take() {
            let _ = fs::remove_file(ready.part_path);
        }
        inner.state.channel = channel;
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
    let _ = fs::remove_file(&updates.part_path);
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
    let channel = {
        let mut inner = updates.inner.lock().unwrap();
        if matches!(inner.state.status, UpdateStatus::Downloading) {
            return Ok(inner.state.clone());
        }
        inner.state.status = UpdateStatus::Checking;
        inner.state.error = None;
        inner.state.progress = None;
        let snapshot = inner.state.clone();
        emit_state(app, &snapshot);
        inner.prefs.channel
    };

    let endpoint = Url::parse(endpoint_for(channel))?;
    let current_version = watchit_server::about::version();
    let builder = app
        .updater_builder()
        .endpoints(vec![endpoint])?
        .version_comparator(move |_current, remote| {
            is_update_available(channel, current_version, &remote.version.to_string())
        });

    let result = builder.build()?.check().await;
    match result {
        Ok(Some(update)) => {
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                if inner.prefs.channel != channel {
                    return Ok(inner.state.clone());
                }
                if let Some(ready) = inner.ready.take() {
                    let _ = fs::remove_file(ready.part_path);
                }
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
                if let Some(ready) = inner.ready.take() {
                    let _ = fs::remove_file(ready.part_path);
                }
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
    let part_path = updates.part_path.clone();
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

    let expected_sha256 = extract_expected_sha256(update.body.as_deref());
    let task_app = app.clone();
    let task_update = update.clone();
    let task_part = part_path.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut downloaded: u64 = 0;
        let mut last_emit = Instant::now() - PROGRESS_EMIT_INTERVAL;
        let bytes = task_update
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
            .map_err(anyhow::Error::from)?;
        write_and_verify_part(&task_part, &bytes, expected_sha256.as_deref())
    });

    {
        let mut inner = updates.inner.lock().unwrap();
        inner.download_abort = Some(handle.inner().abort_handle());
    }

    match handle.await {
        Ok(Ok(())) => {
            let state = {
                let mut inner = updates.inner.lock().unwrap();
                inner.download_abort = None;
                if inner.prefs.channel != channel {
                    let _ = fs::remove_file(&part_path);
                    return Ok(inner.state.clone());
                }
                inner.ready = Some(ReadyInstaller { update, part_path });
                inner.state.status = UpdateStatus::Ready;
                inner.state.progress = None;
                inner.state.error = None;
                inner.state.clone()
            };
            emit_state(app, &state);
            Ok(state)
        }
        Ok(Err(error)) => {
            let _ = fs::remove_file(&part_path);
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
            Err(error)
        }
        Err(_) => {
            let _ = fs::remove_file(&part_path);
            Ok(updates.inner.lock().unwrap().state.clone())
        }
    }
}

fn write_and_verify_part(part_path: &Path, bytes: &[u8], expected_sha256: Option<&str>) -> anyhow::Result<()> {
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut hasher = Sha256::new();
    let mut file = File::create(part_path)?;
    for chunk in bytes.chunks(64 * 1024) {
        hasher.update(chunk);
        file.write_all(chunk)?;
    }
    file.flush()?;
    let actual = hex_encode(&hasher.finalize());
    if let Some(expected) = expected_sha256
        && actual != expected
    {
        let _ = fs::remove_file(part_path);
        anyhow::bail!("Update checksum mismatch (expected {expected}, got {actual}).");
    }
    Ok(())
}

async fn install(app: &AppHandle) -> anyhow::Result<()> {
    let install_error_path = app.state::<Updates>().install_error_path.clone();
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

    let bytes = match fs::read(&installer.part_path) {
        Ok(bytes) => {
            let _ = fs::remove_file(&installer.part_path);
            bytes
        }
        Err(error) => {
            let message = format!("Failed to read staged update: {error}");
            persist_install_error(&install_error_path, &message);
            return Err(error.into());
        }
    };

    server::shutdown_services(app).await;
    if let Err(error) = installer.update.install(bytes) {
        let message = format!("Update installation failed: {error}");
        persist_install_error(&install_error_path, &message);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::storage::TempDir;

    use super::*;

    #[test]
    fn compares_stable_channel_transitions_without_downgrading_nightly() {
        let nightly_numeric_sha = "0.5.4-nightly.202612190328.g0123456";
        assert!(!is_update_available(UpdateChannel::Stable, nightly_numeric_sha, "0.5.4"));
        assert!(!is_update_available(UpdateChannel::Stable, nightly_numeric_sha, "0.5.3"));
        assert!(is_update_available(UpdateChannel::Stable, nightly_numeric_sha, "0.5.5"));
        assert!(is_update_available(UpdateChannel::Stable, nightly_numeric_sha, "v0.5.5"));

        assert!(!is_update_available(UpdateChannel::Stable, "0.5.4", "0.5.4"));
        assert!(!is_update_available(UpdateChannel::Stable, "0.5.4", "0.5.3"));
        assert!(is_update_available(UpdateChannel::Stable, "0.5.4", "0.5.5"));
        assert!(!is_update_available(UpdateChannel::Stable, "0.5.4", nightly_numeric_sha));
        assert_eq!(UpdatePrefs::default().channel, UpdateChannel::Stable);
    }

    #[test]
    fn compares_nightly_channel_transitions_including_numeric_sha_prefix() {
        let nightly = "0.5.4-nightly.202612190328.g0123456";
        assert!(!is_update_available(UpdateChannel::Nightly, nightly, nightly));
        assert!(!is_update_available(
            UpdateChannel::Nightly,
            nightly,
            "0.5.4-nightly.202612190300.g9876543"
        ));
        assert!(is_update_available(
            UpdateChannel::Nightly,
            nightly,
            "0.5.4-nightly.202612190328.g9876543"
        ));
        assert!(is_update_available(
            UpdateChannel::Nightly,
            nightly,
            "0.5.4-nightly.202612190600.g0123456"
        ));
        assert!(is_update_available(
            UpdateChannel::Nightly,
            nightly,
            "0.5.5-nightly.202612190000.g0123456"
        ));

        assert!(is_update_available(UpdateChannel::Nightly, "0.5.4", nightly));
        assert!(!is_update_available(
            UpdateChannel::Nightly,
            "0.5.4",
            "0.5.3-nightly.202612190328.g0123456"
        ));
        assert!(is_update_available(
            UpdateChannel::Nightly,
            "0.5.4",
            "0.5.5-nightly.202612190328.g0123456"
        ));
        assert!(!is_update_available(UpdateChannel::Nightly, "0.5.4", "0.5.5"));
    }

    #[test]
    fn ignores_stale_installer_version_without_resetting_preferences() {
        let prefs: UpdatePrefs = serde_json::from_str(
            r#"{"channel":"nightly","auto_check":false,"installed_nightly_version":"0.4.0-nightly.202612071200.abc1234"}"#,
        )
        .unwrap();
        assert_eq!(prefs.channel, UpdateChannel::Nightly);
        assert!(!prefs.auto_check);
        assert!(serde_json::to_value(prefs).unwrap().get("installed_nightly_version").is_none());
    }

    #[test]
    fn verifies_part_file_sha256_and_deletes_corrupt_download() {
        let dir = TempDir::new("updates-part");
        let path = dir.0.join("installer.part");
        let expected = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        write_and_verify_part(&path, b"hello", Some(expected)).unwrap();
        assert!(path.exists());
        let _ = fs::remove_file(&path);

        let err = write_and_verify_part(&path, b"tampered", Some(expected));
        assert!(err.is_err());
        assert!(!path.exists());
    }

    #[test]
    fn extracts_sha256_from_release_body() {
        let body = "Release notes\nSHA256: 2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824\n";
        assert_eq!(
            extract_expected_sha256(Some(body)).as_deref(),
            Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824")
        );
    }
}
