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
pub enum Activity {
    #[default]
    Idle,
    Tracking { bytes: (u64, u64), since: i64, stalled: bool },
    RetryAt(i64),
}

impl Activity {
    fn observe(&mut self, sample: Option<(u64, u64)>, now: i64) {
        let Some(bytes) = sample else {
            *self = Self::Idle;
            return;
        };
        match self {
            Self::Tracking { bytes: previous, since, stalled } if *previous == bytes => {
                *stalled = now.saturating_sub(*since) >= STALL_SECS;
            }
            _ => *self = Self::Tracking { bytes, since: now, stalled: false },
        }
    }

    pub fn stalled_since(&self) -> Option<i64> {
        match self {
            Self::Tracking { since, stalled: true, .. } => Some(*since),
            _ => None,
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
    } else if matches!(entry.activity, Activity::RetryAt(at) if now < at) {
        Slot::Queued(Some(STALLED))
    } else {
        match admission.admit(&root_of(&entry.record.download_dir), progress.remaining()) {
            Ok(()) => Slot::Active,
            Err(reason) => Slot::Queued(reason.or(entry.activity.stalled_since().map(|_| STALLED))),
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
    let mut last_active = None;
    for entry in &mut line {
        if entry.slot != Slot::Active {
            continue;
        }
        let sample = entry.engine.as_ref().and_then(|view| {
            let live = view.stats.live.as_ref()?;
            Some((live.snapshot.fetched_bytes, view.stats.progress_bytes))
        });
        entry.activity.observe(sample, now);
        if entry.activity.stalled_since().is_none() {
            last_active = last_active.max(Some(entry.queue_rank));
        }
    }
    line.sort_by_key(|entry| {
        let retry = matches!(entry.activity, Activity::RetryAt(_));
        let rank = if retry { last_active.unwrap_or(entry.queue_rank).max(entry.queue_rank) } else { entry.queue_rank };
        (entry.activity.stalled_since().is_some(), rank, retry, entry.queue_rank, entry.record.added_at)
    });
    for entry in line {
        let protected = prebuffering.contains(&entry.record.info_hash);
        entry.slot = slot(entry, settings, &mut admission, now, protected, paused);
        match entry.slot {
            Slot::Active if !matches!(entry.activity, Activity::RetryAt(_)) => {}
            Slot::Queued(_) if entry.activity.stalled_since().is_some() => entry.activity = Activity::RetryAt(now + RETRY_SECS),
            Slot::Queued(_) if matches!(entry.activity, Activity::RetryAt(_)) => {}
            _ => entry.activity = Activity::Idle,
        }
    }
}
