use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use librqbit::{TorrentStats, TorrentStatsState};
use tokio::task::AbortHandle;

use super::engine_view::EngineView;
use super::model::Transfer;
use super::record::{FileRecord, Record};
use super::store::PendingSave;
use crate::engine::{Handle, MetadataFile};
use crate::locations::{LibraryLink, Moving};
use crate::queue::{Activity, Slot};
use crate::readiness::Tracker;

const LEASE_TIMEOUT_SECONDS: i64 = 5 * 60;

pub struct Entry {
    pub record: Record,
    pub(super) notification_paused: bool,
    pub(super) saved: Option<(Record, Vec<FileRecord>)>,
    pub files: Vec<FileRecord>,
    pub available: Vec<MetadataFile>,
    pub handle: Option<Handle>,
    pub engine: Option<EngineView>,
    pub resolving: Option<AbortHandle>,
    pub(crate) tracker_handoff: Option<librqbit::TrackerHandoff>,
    pub(super) identity: Arc<()>,
    leases: HashMap<String, i64>,
    pub(super) transient_stream: bool,
    pub(super) replacement_request: std::sync::Weak<()>,
    pub(super) replacements: BTreeSet<String>,
    pub readers: usize,
    pub live_uploaded: u64,
    pub seeding_millis: u64,
    pub slot: Slot,
    pub activity: Activity,
    pub(super) recovery: Option<Box<dyn super::reader::MediaReader>>,
    pub queue_rank: i64,
    pub queue_position: Option<u32>,
    pub focus: Option<usize>,
    pub prebuffer_file: Option<usize>,
    pub sent: Option<Transfer>,
    pub readiness: Tracker,
    pub relocation: Option<Moving>,
    pub file_error: Option<String>,
    pub library: Vec<LibraryLink>,
    pub import_failed: BTreeSet<usize>,
}

pub struct Progress {
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    pub per_file: Vec<(usize, u64)>,
    pub stats: Option<Arc<TorrentStats>>,
}

impl Entry {
    pub fn new(record: Record, files: Vec<FileRecord>) -> Self {
        Self {
            record,
            notification_paused: false,
            saved: None,
            files,
            available: Vec::new(),
            handle: None,
            engine: None,
            resolving: None,
            tracker_handoff: None,
            identity: Arc::new(()),
            leases: HashMap::new(),
            transient_stream: false,
            replacement_request: std::sync::Weak::new(),
            replacements: BTreeSet::new(),
            readers: 0,
            live_uploaded: 0,
            seeding_millis: 0,
            slot: Slot::default(),
            activity: Activity::default(),
            recovery: None,
            queue_rank: 0,
            queue_position: None,
            focus: None,
            prebuffer_file: None,
            sent: None,
            readiness: Tracker::default(),
            relocation: None,
            file_error: None,
            library: Vec::new(),
            import_failed: BTreeSet::new(),
        }
    }

    pub(crate) fn failed(&self) -> bool {
        (self.handle.is_none() && self.record.error.is_some())
            || self.engine.as_ref().is_some_and(|view| matches!(view.stats.state, TorrentStatsState::Error))
    }

    pub(super) fn needs_save(&self) -> bool {
        self.saved.as_ref().is_none_or(|(record, files)| self.record != *record || self.files != *files)
    }

    pub(super) fn pending_save(&self) -> PendingSave {
        let files = self
            .saved
            .as_ref()
            .is_none_or(|(_, files)| *files != self.files)
            .then(|| self.files.clone());
        PendingSave {
            record: self.record.clone(),
            files,
            rank: self.saved.is_none().then_some(self.queue_rank),
        }
    }

    pub(super) fn mark_saved(&mut self, record: Record, files: Option<Vec<FileRecord>>) {
        if let Some(files) = files {
            self.saved = Some((record, files));
        } else if let Some((saved, _)) = &mut self.saved {
            *saved = record;
        }
    }

    pub(super) fn replacing(&self) -> bool {
        !self.replacements.is_empty() || self.replacement_request.strong_count() > 0
    }

    pub(super) fn hold_lease(&mut self, token: String, now: i64) {
        self.clear_recovery();
        self.leases.insert(token, now);
        self.record.last_used_at = now;
    }

    pub(super) fn release_lease(&mut self, token: &str) -> bool {
        self.leases.remove(token).is_some()
    }

    pub(super) fn expire_leases(&mut self, now: i64) -> bool {
        if self.leases.is_empty() {
            return false;
        }
        self.leases.retain(|_, seen| now.saturating_sub(*seen) < LEASE_TIMEOUT_SECONDS);
        self.leases.is_empty()
    }

    pub fn has_leases(&self) -> bool {
        !self.leases.is_empty()
    }

    pub fn released(&self) -> bool {
        self.transient_stream && self.record.kind == super::model::Kind::Stream && !self.record.pinned && !self.has_leases()
    }

    pub fn selected(&self) -> BTreeSet<usize> {
        self.files.iter().map(|file| file.index).collect()
    }

    pub(super) fn stop_recovery(&mut self) {
        if self.recovery.take().is_some()
            && let Some(handle) = &self.handle
        {
            handle.cancel_peer_discovery();
        }
    }

    pub(crate) fn clear_recovery(&mut self) {
        self.activity = Activity::default();
        self.stop_recovery();
    }

    pub fn attach(&mut self, handle: Handle, available: Vec<MetadataFile>) {
        self.clear_recovery();
        self.handle = Some(handle);
        self.available = available;
        self.engine = None;
    }

    pub fn detach(&mut self) {
        self.clear_recovery();
        self.handle = None;
        self.available.clear();
        self.engine = None;
    }

    pub fn progress(&self) -> Progress {
        let stats = self.engine.as_ref().map(|engine| Arc::clone(&engine.stats));
        let have = stats.as_ref().map(|stats| stats.file_progress.as_slice()).unwrap_or_default();
        let per_file: Vec<(usize, u64)> = self
            .files
            .iter()
            .map(|file| (file.index, have.get(file.index).copied().unwrap_or(0).min(file.size_bytes)))
            .collect();
        Progress {
            size_bytes: self.files.iter().map(|file| file.size_bytes).sum(),
            downloaded_bytes: per_file.iter().map(|(_, bytes)| bytes).sum(),
            per_file,
            stats,
        }
    }

    pub fn file_complete(&self, index: usize) -> bool {
        let Some(file) = self.files.iter().find(|file| file.index == index) else {
            return false;
        };
        self.engine
            .as_ref()
            .and_then(|engine| engine.stats.file_progress.get(index).copied())
            .is_some_and(|have| have >= file.size_bytes)
    }
}

impl Progress {
    pub fn finished(&self) -> bool {
        self.size_bytes > 0 && self.downloaded_bytes >= self.size_bytes
    }

    pub fn remaining(&self) -> u64 {
        self.size_bytes.saturating_sub(self.downloaded_bytes)
    }

    pub fn engine_state(&self) -> Option<TorrentStatsState> {
        self.stats.as_ref().map(|stats| stats.state)
    }

    pub fn is_live(&self) -> bool {
        matches!(self.engine_state(), Some(TorrentStatsState::Live))
    }
}
