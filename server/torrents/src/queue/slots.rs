use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use librqbit::TorrentStatsState;

use super::admission::Admission;
use crate::locations::root_of;
use crate::settings::Settings;
use crate::transfers::evict::STREAM_IDLE_PAUSE_SECS;
use crate::transfers::model::Kind;
use crate::transfers::{Entry, Progress};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    #[default]
    Resolving,
    Failed,
    Verifying,
    Paused,
    Watching,
    Streaming,
    Seeding,
    Finished,
    Active,
    Queued(Option<&'static str>),
}

impl Slot {
    pub fn runs(self) -> bool {
        matches!(self, Self::Watching | Self::Streaming | Self::Seeding | Self::Active)
    }

    pub fn waiting(self) -> Option<&'static str> {
        match self {
            Self::Queued(reason) => reason,
            _ => None,
        }
    }
}

const STALL_SECS: i64 = 90;
const RETRY_SECS: i64 = 60;
const STALLED: &str = "No progress. Retrying automatically.";

#[derive(Default)]
pub struct Activity {
    last_sample: Option<(u64, i64)>,
    retry_at: Option<i64>,
}

impl Activity {
    fn observe(&mut self, slot: Slot, fetched: u64, now: i64) {
        if slot != Slot::Active {
            self.last_sample = None;
            return;
        }
        let (bytes, since) = self.last_sample.get_or_insert((fetched, now));
        if fetched != *bytes {
            *bytes = fetched;
            *since = now;
            self.retry_at = None;
        } else if now.saturating_sub(*since) >= STALL_SECS {
            self.retry_at = Some(now + RETRY_SECS);
            self.last_sample = None;
        }
    }
}

fn seeding_done(entry: &Entry, progress: &Progress, settings: &Settings) -> bool {
    let ratio = if progress.size_bytes == 0 {
        0.0
    } else {
        entry.record.uploaded_bytes as f64 / progress.size_bytes as f64
    };
    settings.seeding_done(ratio, entry.record.seeded_seconds / 60)
}

fn slot(entry: &Entry, settings: &Settings, admission: &mut Admission, now: i64, prebuffering: bool, paused: bool) -> Slot {
    let progress = entry.progress();
    if matches!(progress.engine_state(), Some(TorrentStatsState::Error)) || (entry.handle.is_none() && entry.record.error.is_some()) {
        Slot::Failed
    } else if entry.handle.is_none() || progress.engine_state().is_none() || entry.relocation.is_some() {
        Slot::Resolving
    } else if matches!(progress.engine_state(), Some(TorrentStatsState::Initializing { .. })) {
        Slot::Verifying
    } else if entry.record.paused {
        Slot::Paused
    } else if entry.readers > 0 {
        Slot::Watching
    } else if entry.released() && !prebuffering {
        Slot::Paused
    } else if progress.finished() {
        if seeding_done(entry, &progress, settings) {
            Slot::Finished
        } else {
            Slot::Seeding
        }
    } else if entry.record.kind == Kind::Stream {
        if !prebuffering && now.saturating_sub(entry.record.last_used_at) >= STREAM_IDLE_PAUSE_SECS {
            Slot::Paused
        } else {
            Slot::Streaming
        }
    } else if paused {
        Slot::Queued(Some("Paused while you're watching."))
    } else if !progress.is_live() && entry.activity.retry_at.is_some_and(|retry| now < retry) {
        Slot::Queued(Some(STALLED))
    } else {
        match admission.admit(&root_of(&entry.record.download_dir), progress.remaining()) {
            Ok(()) => Slot::Active,
            Err(reason) => Slot::Queued(reason.or(entry.activity.retry_at.map(|_| STALLED))),
        }
    }
}

pub fn used_by_drive(entries: &HashMap<String, Entry>) -> HashMap<PathBuf, u64> {
    let mut used: HashMap<PathBuf, u64> = HashMap::new();
    for entry in entries.values() {
        *used.entry(root_of(&entry.record.download_dir)).or_insert(0) += entry.progress().downloaded_bytes;
    }
    used
}

pub fn assign_slots(
    entries: &mut HashMap<String, Entry>,
    settings: &Settings,
    used: HashMap<PathBuf, u64>,
    now: i64,
    prebuffering: &HashSet<String>,
    paused: bool,
) {
    let mut admission = Admission::new(settings, used);
    let mut line: Vec<&mut Entry> = entries.values_mut().collect();
    for entry in &mut line {
        let fetched = entry
            .engine
            .as_ref()
            .and_then(|view| view.stats.live.as_ref())
            .map_or(0, |live| live.snapshot.fetched_bytes);
        entry.activity.observe(entry.slot, fetched, now);
    }
    line.sort_by_key(|entry| (entry.activity.retry_at, entry.queue_rank, entry.record.added_at));
    for entry in line {
        let protected = prebuffering.contains(&entry.record.info_hash);
        entry.slot = slot(entry, settings, &mut admission, now, protected, paused);
    }
}
