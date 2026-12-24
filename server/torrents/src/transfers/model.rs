use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::readiness::Readiness;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "torrents/", rename = "TransferKind")]
pub enum Kind {
    Stream,
    Download,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stream => "stream",
            Self::Download => "download",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == "download" { Self::Download } else { Self::Stream }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "torrents/", rename = "TransferState")]
pub enum State {
    Metadata,
    Verifying,
    Queued,
    Downloading,
    Paused,
    Moving,
    Seeding,
    Completed,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct TransferFile {
    pub index: usize,
    pub name: String,
    pub size_bytes: u64,
    pub progress: f64,
    pub title_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct TrackerStats {
    pub pending: usize,
    pub with_peers: usize,
    pub empty: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct PeerStats {
    pub seen: u32,
    pub connecting: u32,
    pub queued: u32,
    pub dead: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "torrents/")]
pub enum StallReason {
    NoPeersSeen,
    Connecting,
    NoConnections,
    NoProgress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "torrents/")]
pub enum StorageBlock {
    DiskBudget,
    DiskSpace,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct Transfer {
    pub id: String,
    pub info_hash: String,
    pub name: String,
    pub title_id: String,
    pub kind: Kind,
    pub state: State,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub storage_block: Option<StorageBlock>,
    pub files: Vec<TransferFile>,
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    pub progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verification_progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stalled_since: Option<i64>,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub peers: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub peer_stats: Option<PeerStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub configured_trackers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tracker_stats: Option<TrackerStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stall_reason: Option<StallReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recovery_attempts: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry_at: Option<i64>,
    pub eta_seconds: Option<u64>,
    pub added_at: i64,
    pub notify_when_ready: bool,
    pub pinned: bool,
    pub readiness: Readiness,
    pub queue_position: Option<u32>,
}
