pub mod routes;
mod store;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

pub use store::{create_table, load, save};

use crate::bandwidth::{Schedule, WhileWatching};

const DEFAULT_DISK_BUDGET_BYTES: u64 = 50 * 1024 * 1024 * 1024;
const DEFAULT_SEED_RATIO: f64 = 1.0;
const DEFAULT_MAX_ACTIVE: u32 = 3;
const MAX_ACTIVE_LIMIT: u32 = 50;
const DEFAULT_ALT_DOWNLOAD_BPS: u32 = 1024 * 1024;
const DEFAULT_ALT_UPLOAD_BPS: u32 = 256 * 1024;
const DEFAULT_WHILE_WATCHING_BPS: u32 = 1024 * 1024;

fn default_auto_remove_watched() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/", rename = "TorrentSettings")]
pub struct Settings {
    #[ts(type = "string")]
    pub download_dir: PathBuf,
    pub disk_budget_bytes: Option<u64>,
    pub max_download_bps: Option<u32>,
    pub max_upload_bps: Option<u32>,
    pub seed_ratio: Option<f64>,
    pub seed_minutes: Option<u32>,
    pub max_active: u32,
    pub alt_download_bps: Option<u32>,
    pub alt_upload_bps: Option<u32>,
    pub schedule: Schedule,
    pub while_watching: WhileWatching,
    pub while_watching_bps: Option<u32>,
    #[serde(default = "default_auto_remove_watched")]
    pub auto_remove_watched: bool,
}

impl Settings {
    pub fn defaults(download_dir: PathBuf) -> Self {
        Self {
            download_dir,
            disk_budget_bytes: Some(DEFAULT_DISK_BUDGET_BYTES),
            max_download_bps: None,
            max_upload_bps: None,
            seed_ratio: Some(DEFAULT_SEED_RATIO),
            seed_minutes: None,
            max_active: DEFAULT_MAX_ACTIVE,
            alt_download_bps: Some(DEFAULT_ALT_DOWNLOAD_BPS),
            alt_upload_bps: Some(DEFAULT_ALT_UPLOAD_BPS),
            schedule: Schedule::defaults(),
            while_watching: WhileWatching::Pause,
            while_watching_bps: Some(DEFAULT_WHILE_WATCHING_BPS),
            auto_remove_watched: true,
        }
    }

    pub fn portable(&self) -> AppResult<Map<String, Value>> {
        let mut fields = self.fields()?;
        fields.remove("download_dir");
        Ok(fields)
    }

    fn fields(&self) -> AppResult<Map<String, Value>> {
        match serde_json::to_value(self).map_err(AppError::internal)? {
            Value::Object(fields) => Ok(fields),
            _ => Err(AppError::internal("Invalid settings format")),
        }
    }

    pub fn from_backup(download_dir: PathBuf, mut fields: Map<String, Value>) -> AppResult<Self> {
        for key in ["download_dir", "torrent_port", "update_channel"] {
            fields.remove(key);
        }
        Self::defaults(download_dir).patched(fields)
    }

    fn patched(&self, fields: Map<String, Value>) -> AppResult<Self> {
        let mut merged = self.fields()?;
        merged.extend(fields);
        serde_json::from_value(merged.into()).map_err(|error| AppError::bad_request(format!("Invalid download settings: {error}")))
    }

    pub fn validated(mut self) -> AppResult<Self> {
        if !self.download_dir.is_absolute() {
            return Err(AppError::bad_request("The download folder must be a full path, such as D:\\Media."));
        }
        if self.disk_budget_bytes == Some(0) {
            return Err(AppError::bad_request("The disk budget must be above zero, or empty for no limit."));
        }
        if self.max_active == 0 || self.max_active > MAX_ACTIVE_LIMIT {
            return Err(AppError::bad_request(format!(
                "Active downloads must be between 1 and {MAX_ACTIVE_LIMIT}."
            )));
        }
        let rates = [
            self.max_download_bps,
            self.max_upload_bps,
            self.alt_download_bps,
            self.alt_upload_bps,
            self.while_watching_bps,
        ];
        if rates.contains(&Some(0)) {
            return Err(AppError::bad_request("Rate limits must be above zero, or empty for no limit."));
        }
        if self.while_watching == WhileWatching::Throttle && self.while_watching_bps.is_none() {
            return Err(AppError::bad_request("Set the speed background downloads may use while you watch."));
        }
        self.schedule = self.schedule.validated()?;
        if self.seed_ratio.is_some_and(|ratio| !ratio.is_finite() || ratio < 0.0) {
            return Err(AppError::bad_request("The seeding ratio must be zero or more."));
        }
        std::fs::create_dir_all(&self.download_dir)
            .map_err(|error| AppError::bad_request(format!("{} can't be used: {error}.", self.download_dir.display())))?;
        Ok(self)
    }

    pub fn download_dir(&self) -> &Path {
        &self.download_dir
    }

    pub fn seeding_done(&self, ratio: f64, seeded_minutes: u64) -> bool {
        let ratio_reached = self.seed_ratio.is_some_and(|limit| ratio >= limit);
        let time_reached = self.seed_minutes.is_some_and(|limit| seeded_minutes >= u64::from(limit));
        ratio_reached || time_reached
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    fn test_settings(dir: &Path) -> Settings {
        Settings::defaults(dir.to_path_buf())
    }

    #[test]
    fn rejects_zero_disk_budget_and_out_of_range_max_active() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("watchit-settings-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut zero_budget = test_settings(&dir);
        zero_budget.disk_budget_bytes = Some(0);
        assert_eq!(zero_budget.validated().unwrap_err().status, StatusCode::BAD_REQUEST);

        let mut unlimited_budget = test_settings(&dir);
        unlimited_budget.disk_budget_bytes = None;
        assert!(unlimited_budget.validated().is_ok());

        let mut zero_active = test_settings(&dir);
        zero_active.max_active = 0;
        assert_eq!(zero_active.validated().unwrap_err().status, StatusCode::BAD_REQUEST);

        let mut huge_active = test_settings(&dir);
        huge_active.max_active = MAX_ACTIVE_LIMIT + 1;
        assert_eq!(huge_active.validated().unwrap_err().status, StatusCode::BAD_REQUEST);

        let mut max_ok = test_settings(&dir);
        max_ok.max_active = MAX_ACTIVE_LIMIT;
        assert!(max_ok.validated().is_ok());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
