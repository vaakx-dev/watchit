use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::{AppHandle, Manager};

use crate::logging;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn data_dir(app: &AppHandle) -> PathBuf {
    match std::env::var_os("WATCHIT_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

pub fn config_dir(app: &AppHandle) -> PathBuf {
    match std::env::var_os("WATCHIT_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

pub fn backup_path(path: &Path) -> PathBuf {
    append_suffix(path, ".bak")
}

pub fn corrupt_path(path: &Path) -> PathBuf {
    append_suffix(path, ".corrupt")
}

fn temp_path(path: &Path) -> PathBuf {
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    append_suffix(path, &format!(".{pid}.{seq}.tmp"))
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    if path.exists() {
        let _ = fs::copy(path, backup_path(path));
    }
    replace_file(path, json.as_bytes())
}

fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = temp_path(path);
    fs::write(&tmp, bytes)?;
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    if path.exists() {
        match fs::read_to_string(path).ok().and_then(|raw| serde_json::from_str::<T>(&raw).ok()) {
            Some(value) => return Some(value),
            None => {
                quarantine_corrupt(path);
            }
        }
    }
    let backup = backup_path(path);
    if !backup.exists() {
        return None;
    }
    let raw = fs::read_to_string(&backup).ok()?;
    let value = serde_json::from_str::<T>(&raw).ok()?;
    let _ = replace_file(path, raw.as_bytes());
    Some(value)
}

fn quarantine_corrupt(path: &Path) {
    let target = corrupt_path(path);
    if let Err(error) = fs::rename(path, &target) {
        logging::log("storage", format!("cannot quarantine corrupt {}: {error}", path.display()));
    } else {
        logging::log("storage", format!("quarantined corrupt file to {}", target.display()));
    }
}

#[cfg(test)]
pub(crate) struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub(crate) fn new(label: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("watchit-test-{label}-{pid}-{seq}"));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde::{Deserialize, Serialize};

    use super::{TempDir, backup_path, corrupt_path, read_json, write_json};

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct Sample {
        count: u32,
    }

    #[test]
    fn writes_atomically_and_keeps_backup() {
        let dir = TempDir::new("storage-atomic");
        let path = dir.0.join("state.json");
        write_json(&path, &Sample { count: 1 }).unwrap();
        write_json(&path, &Sample { count: 2 }).unwrap();

        assert_eq!(read_json::<Sample>(&path), Some(Sample { count: 2 }));
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn quarantines_corrupt_file_and_recovers_from_backup() {
        let dir = TempDir::new("storage-corrupt");
        let path = dir.0.join("state.json");
        write_json(&path, &Sample { count: 7 }).unwrap();
        write_json(&path, &Sample { count: 8 }).unwrap();
        fs::write(&path, "{not valid json").unwrap();

        let loaded: Option<Sample> = read_json(&path);
        assert_eq!(loaded, Some(Sample { count: 7 }));
        assert!(corrupt_path(&path).exists());
    }

    #[test]
    fn preserves_valid_backup_when_quarantine_fails() {
        let dir = TempDir::new("storage-quarantine-fail");
        let path = dir.0.join("state.json");
        write_json(&path, &Sample { count: 7 }).unwrap();
        write_json(&path, &Sample { count: 8 }).unwrap();
        fs::write(&path, "{not valid json").unwrap();

        let blocker = corrupt_path(&path);
        fs::create_dir_all(&blocker).unwrap();
        fs::write(blocker.join("keep"), b"block").unwrap();

        let loaded: Option<Sample> = read_json(&path);
        assert_eq!(loaded, Some(Sample { count: 7 }));
        assert!(blocker.is_dir());

        let backup_raw = fs::read_to_string(backup_path(&path)).unwrap();
        assert_eq!(serde_json::from_str::<Sample>(&backup_raw).unwrap(), Sample { count: 7 });
        assert_eq!(read_json::<Sample>(&path), Some(Sample { count: 7 }));
    }
}
