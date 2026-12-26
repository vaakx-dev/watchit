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

struct Candidate {
    version: String,
    body: Option<String>,
    published_at: Option<String>,
}

enum BeginDownload {
    AlreadyReady(UpdateState),
    Started {
        update: Update,
        channel: UpdateChannel,
        generation: u64,
        snapshot: UpdateState,
    },
}

struct Inner {
    current_version: String,
    prefs: UpdatePrefs,
    status: UpdateStatus,
    candidate: Option<Candidate>,
    progress: Option<UpdateProgress>,
    error: Option<String>,
    pending: Option<Update>,
    ready: Option<ReadyInstaller>,
    download_abort: Option<AbortHandle>,
    download_generation: u64,
}

impl Inner {
    fn new(current_version: String, prefs: UpdatePrefs, previous_error: Option<String>) -> Self {
        let status = if previous_error.is_some() {
            UpdateStatus::Error
        } else {
            UpdateStatus::Idle
        };
        Self {
            current_version,
            prefs,
            status,
            candidate: None,
            progress: None,
            error: previous_error,
            pending: None,
            ready: None,
            download_abort: None,
            download_generation: 0,
        }
    }

    fn snapshot(&self) -> UpdateState {
        UpdateState {
            current_version: self.current_version.clone(),
            channel: self.prefs.channel,
            auto_check: self.prefs.auto_check,
            status: self.status,
            available_version: self.candidate.as_ref().map(|item| item.version.clone()),
            body: self.candidate.as_ref().and_then(|item| item.body.clone()),
            published_at: self.candidate.as_ref().and_then(|item| item.published_at.clone()),
            progress: self.progress.clone(),
            error: self.error.clone(),
        }
    }

    fn should_auto_check(&self) -> bool {
        self.prefs.auto_check
            && !matches!(
                self.status,
                UpdateStatus::Checking | UpdateStatus::Downloading | UpdateStatus::Ready
            )
    }

    fn abort_download(&mut self) {
        if let Some(abort) = self.download_abort.take() {
            abort.abort();
        }
    }

    fn clear_ready(&mut self) {
        if let Some(ready) = self.ready.take() {
            let _ = fs::remove_file(ready.part_path);
        }
    }

    fn set_channel(&mut self, channel: UpdateChannel) -> (UpdatePrefs, UpdateState) {
        self.abort_download();
        self.clear_ready();
        self.prefs.channel = channel;
        self.pending = None;
        self.candidate = None;
        self.status = UpdateStatus::Idle;
        self.progress = None;
        self.error = None;
        (self.prefs.clone(), self.snapshot())
    }

    fn set_auto_check(&mut self, enabled: bool) -> (UpdatePrefs, UpdateState) {
        self.prefs.auto_check = enabled;
        (self.prefs.clone(), self.snapshot())
    }

    fn cancel_download(&mut self, part_path: &Path) -> UpdateState {
        let was_downloading = self.status == UpdateStatus::Downloading;
        if was_downloading {
            self.download_generation = self.download_generation.wrapping_add(1);
            self.abort_download();
            if self.ready.is_none() {
                let _ = fs::remove_file(part_path);
            }
        }
        self.progress = None;
        self.error = None;
        self.status = if self.ready.is_some() {
            UpdateStatus::Ready
        } else if self.pending.is_some() {
            UpdateStatus::Available
        } else {
            UpdateStatus::Idle
        };
        self.snapshot()
    }

    fn begin_check(&mut self) -> Option<(UpdateChannel, UpdateState)> {
        if self.status == UpdateStatus::Downloading {
            return None;
        }
        self.status = UpdateStatus::Checking;
        self.error = None;
        self.progress = None;
        Some((self.prefs.channel, self.snapshot()))
    }

    fn finish_check_available(&mut self, channel: UpdateChannel, update: Update) -> Option<UpdateState> {
        if self.status != UpdateStatus::Checking || self.prefs.channel != channel {
            return None;
        }
        self.clear_ready();
        self.candidate = Some(Candidate {
            version: update.version.clone(),
            body: update.body.clone(),
            published_at: update.date.map(|date| date.to_string()),
        });
        self.status = UpdateStatus::Available;
        self.progress = None;
        self.error = None;
        self.pending = Some(update);
        Some(self.snapshot())
    }

    fn finish_check_up_to_date(&mut self, channel: UpdateChannel) -> Option<UpdateState> {
        if self.status != UpdateStatus::Checking || self.prefs.channel != channel {
            return None;
        }
        self.pending = None;
        self.clear_ready();
        self.candidate = None;
        self.status = UpdateStatus::UpToDate;
        self.progress = None;
        self.error = None;
        Some(self.snapshot())
    }

    fn finish_error(&mut self, channel: UpdateChannel, message: String) -> Option<UpdateState> {
        if self.status != UpdateStatus::Checking || self.prefs.channel != channel {
            return None;
        }
        self.status = UpdateStatus::Error;
        self.progress = None;
        self.error = Some(message);
        Some(self.snapshot())
    }

    fn begin_download(&mut self) -> anyhow::Result<BeginDownload> {
        if self.status == UpdateStatus::Downloading {
            anyhow::bail!("Update download is already in progress.");
        }
        if self.ready.is_some() {
            self.status = UpdateStatus::Ready;
            return Ok(BeginDownload::AlreadyReady(self.snapshot()));
        }
        let update = self
            .pending
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Check for updates first."))?;
        self.abort_download();
        self.download_generation = self.download_generation.wrapping_add(1);
        let generation = self.download_generation;
        self.status = UpdateStatus::Downloading;
        self.error = None;
        self.progress = Some(UpdateProgress {
            downloaded: 0,
            total: None,
            percent: Some(0.0),
        });
        Ok(BeginDownload::Started {
            update,
            channel: self.prefs.channel,
            generation,
            snapshot: self.snapshot(),
        })
    }

    fn attach_download_abort(&mut self, generation: u64, abort: AbortHandle) -> bool {
        if self.status == UpdateStatus::Downloading && self.download_generation == generation {
            self.download_abort = Some(abort);
            true
        } else {
            abort.abort();
            false
        }
    }

    fn update_progress(&mut self, generation: u64, progress: UpdateProgress) -> Option<UpdateState> {
        if self.status != UpdateStatus::Downloading || self.download_generation != generation {
            return None;
        }
        self.progress = Some(progress);
        Some(self.snapshot())
    }

    fn finish_download_ready(
        &mut self,
        channel: UpdateChannel,
        generation: u64,
        update: Update,
        part_path: PathBuf,
    ) -> Option<UpdateState> {
        if self.status != UpdateStatus::Downloading
            || self.prefs.channel != channel
            || self.download_generation != generation
        {
            let _ = fs::remove_file(&part_path);
            return None;
        }
        self.download_abort = None;
        self.ready = Some(ReadyInstaller { update, part_path });
        self.status = UpdateStatus::Ready;
        self.progress = None;
        self.error = None;
        Some(self.snapshot())
    }

    fn finish_download_error(&mut self, channel: UpdateChannel, generation: u64, message: String) -> Option<UpdateState> {
        if self.status != UpdateStatus::Downloading
            || self.prefs.channel != channel
            || self.download_generation != generation
        {
            return None;
        }
        self.download_abort = None;
        self.status = UpdateStatus::Error;
        self.progress = None;
        self.error = Some(message);
        Some(self.snapshot())
    }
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
    let config_dir = storage::config_dir(app);
    let data_dir = storage::data_dir(app);
    let prefs_path = config_dir.join(PREFS_FILE);
    let install_error_path = config_dir.join(INSTALL_ERROR_FILE);
    let part_path = data_dir.join("updates").join(PART_FILE_NAME);
    let _ = fs::remove_file(&part_path);

    let prefs = load_prefs(&prefs_path);
    let previous_error = consume_persisted_error(&install_error_path);
    let inner = Inner::new(watchit_server::about::version().to_string(), prefs, previous_error);
    app.manage(Updates {
        prefs_path,
        install_error_path,
        part_path,
        inner: Mutex::new(inner),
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
    app.state::<Updates>().inner.lock().unwrap().should_auto_check()
}

#[tauri::command]
pub fn get_update_state(app: AppHandle) -> UpdateState {
    app.state::<Updates>().inner.lock().unwrap().snapshot()
}

#[tauri::command]
pub fn set_update_channel(app: AppHandle, channel: UpdateChannel) -> UpdateState {
    let updates = app.state::<Updates>();
    let (prefs, state) = updates.inner.lock().unwrap().set_channel(channel);
    save_prefs(&updates.prefs_path, &prefs);
    emit_state(&app, &state);
    state
}

#[tauri::command]
pub fn set_auto_check_updates(app: AppHandle, enabled: bool) -> UpdateState {
    let updates = app.state::<Updates>();
    let (prefs, state) = updates.inner.lock().unwrap().set_auto_check(enabled);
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
    let state = updates.inner.lock().unwrap().cancel_download(&updates.part_path);
    emit_state(&app, &state);
    state
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app).await.map_err(|error| error.to_string())
}

async fn check(app: &AppHandle) -> anyhow::Result<UpdateState> {
    let updates = app.state::<Updates>();
    let (channel, checking_state) = {
        let mut inner = updates.inner.lock().unwrap();
        let Some(started) = inner.begin_check() else {
            return Ok(inner.snapshot());
        };
        started
    };
    emit_state(app, &checking_state);

    let endpoint = Url::parse(endpoint_for(channel))?;
    let current_version = watchit_server::about::version();
    let builder = app
        .updater_builder()
        .endpoints(vec![endpoint])?
        .version_comparator(move |_current, remote| {
            is_update_available(channel, current_version, &remote.version.to_string())
        });

    match builder.build()?.check().await {
        Ok(Some(update)) => {
            let next = updates.inner.lock().unwrap().finish_check_available(channel, update);
            match next {
                Some(state) => {
                    emit_state(app, &state);
                    Ok(state)
                }
                None => Ok(updates.inner.lock().unwrap().snapshot()),
            }
        }
        Ok(None) => {
            let next = updates.inner.lock().unwrap().finish_check_up_to_date(channel);
            match next {
                Some(state) => {
                    emit_state(app, &state);
                    Ok(state)
                }
                None => Ok(updates.inner.lock().unwrap().snapshot()),
            }
        }
        Err(error) => {
            let next = updates.inner.lock().unwrap().finish_error(channel, error.to_string());
            match next {
                Some(state) => {
                    emit_state(app, &state);
                    Err(error.into())
                }
                None => Ok(updates.inner.lock().unwrap().snapshot()),
            }
        }
    }
}

async fn download(app: &AppHandle) -> anyhow::Result<UpdateState> {
    let updates = app.state::<Updates>();
    let part_path = updates.part_path.clone();
    let (update, channel, generation, downloading_state) = match updates.inner.lock().unwrap().begin_download()? {
        BeginDownload::AlreadyReady(state) => return Ok(state),
        BeginDownload::Started {
            update,
            channel,
            generation,
            snapshot,
        } => (update, channel, generation, snapshot),
    };
    emit_state(app, &downloading_state);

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
                    let snapshot = task_app
                        .state::<Updates>()
                        .inner
                        .lock()
                        .unwrap()
                        .update_progress(generation, progress);
                    if let Some(snapshot) = snapshot {
                        emit_state(&task_app, &snapshot);
                    }
                },
                || {},
            )
            .await
            .map_err(anyhow::Error::from)?;
        write_and_verify_part(&task_part, &bytes, expected_sha256.as_deref())
    });

    let attached = updates
        .inner
        .lock()
        .unwrap()
        .attach_download_abort(generation, handle.inner().abort_handle());
    if !attached {
        return Ok(updates.inner.lock().unwrap().snapshot());
    }

    match handle.await {
        Ok(Ok(())) => {
            let next = updates
                .inner
                .lock()
                .unwrap()
                .finish_download_ready(channel, generation, update, part_path);
            match next {
                Some(state) => {
                    emit_state(app, &state);
                    Ok(state)
                }
                None => Ok(updates.inner.lock().unwrap().snapshot()),
            }
        }
        Ok(Err(error)) => {
            let next = {
                let mut inner = updates.inner.lock().unwrap();
                let next = inner.finish_download_error(channel, generation, error.to_string());
                if next.is_some() && inner.ready.is_none() {
                    let _ = fs::remove_file(&part_path);
                }
                next
            };
            match next {
                Some(state) => {
                    emit_state(app, &state);
                    Err(error)
                }
                None => Ok(updates.inner.lock().unwrap().snapshot()),
            }
        }
        Err(_) => Ok(updates.inner.lock().unwrap().snapshot()),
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
        logging::log("updates", &message);
        persist_install_error(&install_error_path, &message);
        app.restart();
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

    #[test]
    fn channel_switch_resets_state_and_rejects_stale_channel_results() {
        let mut inner = Inner::new("0.5.12".to_string(), UpdatePrefs::default(), Some("previous error".to_string()));
        assert_eq!(inner.snapshot().status, UpdateStatus::Error);
        assert!(inner.should_auto_check());

        let (channel, checking) = inner.begin_check().unwrap();
        assert_eq!(channel, UpdateChannel::Stable);
        assert_eq!(checking.status, UpdateStatus::Checking);
        assert!(!inner.should_auto_check());

        let (prefs, switched) = inner.set_channel(UpdateChannel::Nightly);
        assert_eq!(prefs.channel, UpdateChannel::Nightly);
        assert_eq!(switched.channel, UpdateChannel::Nightly);
        assert_eq!(switched.status, UpdateStatus::Idle);
        assert!(switched.error.is_none());

        assert!(inner.finish_check_up_to_date(UpdateChannel::Stable).is_none());
        assert!(inner.finish_error(UpdateChannel::Stable, "stale".to_string()).is_none());
        assert!(inner.finish_check_up_to_date(UpdateChannel::Nightly).is_none());
        assert_eq!(inner.snapshot().status, UpdateStatus::Idle);

        let (nightly_channel, _) = inner.begin_check().unwrap();
        assert_eq!(nightly_channel, UpdateChannel::Nightly);
        let up_to_date = inner.finish_check_up_to_date(UpdateChannel::Nightly).unwrap();
        assert_eq!(up_to_date.status, UpdateStatus::UpToDate);
    }

    #[test]
    fn cancel_does_not_delete_part_file_when_not_downloading_and_rejects_overlapping_download() {
        let dir = TempDir::new("updates-cancel");
        let part = dir.0.join("watchit-update.part");
        fs::write(&part, b"staged").unwrap();

        let mut inner = Inner::new("0.5.12".to_string(), UpdatePrefs::default(), None);
        inner.status = UpdateStatus::Ready;
        let state = inner.cancel_download(&part);
        assert!(part.exists());
        assert_eq!(state.status, UpdateStatus::Idle);

        inner.status = UpdateStatus::Downloading;
        assert!(inner.begin_download().is_err());
    }
}
