use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::logging;
use crate::storage;

const SENTINEL_FILE: &str = "running";
const CRASH_HISTORY_FILE: &str = "crash-history.json";
const CRASH_LOOP_WINDOW_SECS: u64 = 15;
const ARCHIVE_FILES: &[&str] = &["window-state.json", "tray-prefs.json", CRASH_HISTORY_FILE];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryState {
    pub recovered: bool,
    pub crash_loop: bool,
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Sentinel {
    started_at: u64,
    timestamp: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CrashHistory {
    last_crash_at: Option<u64>,
}

pub struct Recovery {
    config_dir: PathBuf,
    state: Mutex<RecoveryState>,
}

impl Recovery {
    pub fn initialize_in(config_dir: PathBuf, now: u64) -> Self {
        let sentinel_path = config_dir.join(SENTINEL_FILE);
        let history_path = config_dir.join(CRASH_HISTORY_FILE);
        let sentinel_existed = sentinel_path.exists() || storage::backup_path(&sentinel_path).exists();
        let previous: Option<Sentinel> = storage::read_json(&sentinel_path);
        let (recovered, crash_loop, timestamp) = match previous {
            Some(prev) => {
                let history: CrashHistory = storage::read_json(&history_path).unwrap_or_default();
                let rapid = now.saturating_sub(prev.started_at) <= CRASH_LOOP_WINDOW_SECS
                    || history
                        .last_crash_at
                        .is_some_and(|last| now.saturating_sub(last) <= CRASH_LOOP_WINDOW_SECS);
                let _ = storage::write_json(&history_path, &CrashHistory { last_crash_at: Some(now) });
                (true, rapid, Some(prev.timestamp))
            }
            None if sentinel_existed => {
                let history: CrashHistory = storage::read_json(&history_path).unwrap_or_default();
                let rapid = history
                    .last_crash_at
                    .is_some_and(|last| now.saturating_sub(last) <= CRASH_LOOP_WINDOW_SECS);
                let _ = storage::write_json(&history_path, &CrashHistory { last_crash_at: Some(now) });
                (true, rapid, None)
            }
            None => (false, false, None),
        };
        let current = Sentinel {
            started_at: now,
            timestamp: format!("{now}"),
        };
        if let Err(error) = storage::write_json(&sentinel_path, &current) {
            logging::log("recovery", format!("cannot write running sentinel: {error}"));
        }
        Self {
            config_dir,
            state: Mutex::new(RecoveryState {
                recovered,
                crash_loop,
                timestamp,
            }),
        }
    }

    pub fn state(&self) -> RecoveryState {
        self.state.lock().unwrap().clone()
    }

    pub fn clear_sentinel(&self) {
        let sentinel_path = self.config_dir.join(SENTINEL_FILE);
        let _ = fs::remove_file(&sentinel_path);
        let _ = fs::remove_file(storage::backup_path(&sentinel_path));
    }

    pub fn archive_session(&self, now: u64) -> Result<String, String> {
        let archive_dir = self.config_dir.join(format!("recovered-archive-{now}"));
        fs::create_dir_all(&archive_dir).map_err(|error| error.to_string())?;
        for name in ARCHIVE_FILES {
            let source = self.config_dir.join(name);
            if source.exists() {
                let target = archive_dir.join(name);
                fs::copy(&source, &target).map_err(|error| error.to_string())?;
                let _ = fs::remove_file(&source);
                let _ = fs::remove_file(storage::backup_path(&source));
            }
        }
        let mut guard = self.state.lock().unwrap();
        guard.recovered = false;
        guard.crash_loop = false;
        guard.timestamp = None;
        Ok(archive_dir.to_string_lossy().into_owned())
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn init(app: &AppHandle) {
    let config_dir = storage::config_dir(app);
    app.manage(Recovery::initialize_in(config_dir, now_secs()));
}

pub fn mark_clean_exit(app: &AppHandle) {
    if let Some(recovery) = app.try_state::<Recovery>() {
        recovery.clear_sentinel();
    }
}

#[tauri::command]
pub fn get_recovery_state(recovery: State<Recovery>) -> RecoveryState {
    recovery.state()
}

#[tauri::command]
pub fn archive_recovered_session(recovery: State<Recovery>) -> Result<String, String> {
    recovery.archive_session(now_secs())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::storage::TempDir;

    use super::{Recovery, SENTINEL_FILE};

    #[test]
    fn clean_exit_prevents_recovery_on_next_launch() {
        let dir = TempDir::new("recovery-clean");
        let first = Recovery::initialize_in(dir.0.clone(), 1000);
        assert!(!first.state().recovered);
        assert!(dir.0.join(SENTINEL_FILE).exists());
        first.clear_sentinel();

        let second = Recovery::initialize_in(dir.0.clone(), 1010);
        assert!(!second.state().recovered);
        assert!(!second.state().crash_loop);
    }

    #[test]
    fn detects_unclean_exit_and_crash_loop_within_15s() {
        let dir = TempDir::new("recovery-crash");
        let _first = Recovery::initialize_in(dir.0.clone(), 1000);

        let second = Recovery::initialize_in(dir.0.clone(), 1010);
        let state = second.state();
        assert!(state.recovered);
        assert!(state.crash_loop);
        assert_eq!(state.timestamp.as_deref(), Some("1000"));
    }

    #[test]
    fn archives_state_without_deleting_evidence() {
        let dir = TempDir::new("recovery-archive");
        fs::write(dir.0.join("window-state.json"), "{\"width\":1280}").unwrap();
        let _first = Recovery::initialize_in(dir.0.clone(), 2000);
        let second = Recovery::initialize_in(dir.0.clone(), 2100);
        assert!(second.state().recovered);
        assert!(!second.state().crash_loop);

        let archived = PathBuf::from(second.archive_session(2105).unwrap());
        assert!(archived.join("window-state.json").exists());
        assert!(!dir.0.join("window-state.json").exists());
        assert!(!second.state().recovered);
    }

    #[test]
    fn treats_corrupted_running_sentinel_as_unclean_exit() {
        let dir = TempDir::new("recovery-corrupt-sentinel");
        fs::write(dir.0.join(SENTINEL_FILE), "{corrupted").unwrap();

        let recovered = Recovery::initialize_in(dir.0.clone(), 3000);
        let state = recovered.state();
        assert!(state.recovered);
        assert!(!state.crash_loop);
        assert_eq!(state.timestamp, None);
    }
}
