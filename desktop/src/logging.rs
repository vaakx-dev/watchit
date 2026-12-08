use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

const LOG_FILE_NAME: &str = "watchit-desktop.log";
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

static LOGGER: OnceLock<Mutex<RotatingLog>> = OnceLock::new();

pub struct RotatingLog {
    path: PathBuf,
    max_bytes: u64,
}

impl RotatingLog {
    pub fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self { path, max_bytes }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let incoming = (line.len() + 1) as u64;
        if self.should_rotate(incoming) {
            self.rotate()?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&self.path)?;
        writeln!(file, "{line}")
    }

    fn should_rotate(&self, incoming: u64) -> bool {
        let current = fs::metadata(&self.path).map(|meta| meta.len()).unwrap_or(0);
        current > 0 && current.saturating_add(incoming) > self.max_bytes
    }

    fn rotate(&self) -> std::io::Result<()> {
        let backup = backup_path(&self.path);
        if backup.exists() {
            fs::remove_file(&backup)?;
        }
        if self.path.exists() {
            fs::rename(&self.path, &backup)?;
        }
        File::create(&self.path)?;
        Ok(())
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

fn timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn init(app: &AppHandle) {
    let Ok(data_dir) = app.path().app_data_dir() else {
        return;
    };
    let path = data_dir.join("logs").join(LOG_FILE_NAME);
    let _ = LOGGER.set(Mutex::new(RotatingLog::new(path, MAX_LOG_BYTES)));
}

pub fn read_recent_logs(max_bytes: usize) -> String {
    let Some(logger) = LOGGER.get() else {
        return String::new();
    };
    let path = match logger.lock() {
        Ok(guard) => guard.path().to_path_buf(),
        Err(_) => return String::new(),
    };
    let mut combined = String::new();
    let backup = backup_path(&path);
    if let Ok(old) = fs::read_to_string(&backup) {
        combined.push_str(&old);
    }
    if let Ok(current) = fs::read_to_string(&path) {
        combined.push_str(&current);
    }
    if combined.len() <= max_bytes {
        return combined;
    }
    let mut start = combined.len() - max_bytes;
    while start < combined.len() && !combined.is_char_boundary(start) {
        start += 1;
    }
    combined[start..].to_string()
}

pub fn log(target: &str, message: impl AsRef<str>) {
    let line = format!("[{}] [{}] {}", timestamp_secs(), target, message.as_ref());
    if let Some(logger) = LOGGER.get()
        && let Ok(mut guard) = logger.lock()
    {
        let _ = guard.write_line(&line);
    }
    #[cfg(debug_assertions)]
    eprintln!("{line}");
}

#[cfg(test)]
mod tests {
    use super::{RotatingLog, backup_path};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_log_path(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("watchit-log-test-{name}-{nanos}")).join("watchit-desktop.log")
    }

    #[test]
    fn rotates_when_exceeding_max_bytes() {
        let path = temp_log_path("rotate");
        let backup = backup_path(&path);
        let mut log = RotatingLog::new(path.clone(), 40);

        log.write_line("first-entry-1234567890").unwrap();
        log.write_line("second-entry-1234567890").unwrap();
        assert!(backup.exists());

        let rotated = fs::read_to_string(&backup).unwrap();
        let current = fs::read_to_string(&path).unwrap();
        assert!(rotated.contains("first-entry-1234567890"));
        assert!(current.contains("second-entry-1234567890"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn overwrites_previous_backup_on_second_rotation() {
        let path = temp_log_path("overwrite");
        let backup = backup_path(&path);
        let mut log = RotatingLog::new(path.clone(), 20);

        log.write_line("aaaaaaaaaaaaaaa").unwrap();
        log.write_line("bbbbbbbbbbbbbbb").unwrap();
        log.write_line("ccccccccccccccc").unwrap();

        let rotated = fs::read_to_string(&backup).unwrap();
        let current = fs::read_to_string(&path).unwrap();
        assert_eq!(rotated.trim(), "bbbbbbbbbbbbbbb");
        assert_eq!(current.trim(), "ccccccccccccccc");

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
