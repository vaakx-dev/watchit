use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use librqbit::{TorrentStats, TorrentStatsState};

use super::admission::{Admission, WaitReason};
use crate::locations::root_of;
use crate::settings::Settings;
use crate::transfers::evict::STREAM_IDLE_PAUSE_SECS;
use crate::transfers::model::{Kind, StorageBlock};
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
    Queued(Option<WaitReason>),
}

impl Slot {
    pub fn runs(self) -> bool {
        matches!(self, Self::Watching | Self::Streaming | Self::Seeding | Self::Active)
    }

    pub fn waiting(self) -> Option<&'static str> {
        match self {
            Self::Queued(reason) => reason.map(WaitReason::message),
            _ => None,
        }
    }

    pub fn storage_block(self) -> Option<StorageBlock> {
        match self {
            Self::Queued(reason) => reason.and_then(WaitReason::storage_block),
            _ => None,
        }
    }
}

const RECOVERY_SECS: i64 = 2;
const YIELD_SECS: i64 = 9;
const RETRY_SECS: i64 = 8;

#[derive(Default)]
pub enum Activity {
    #[default]
    Idle,
    Tracking {
        bytes: (u64, u64),
        since: i64,
        confirmed: bool,
        attempts: u32,
        retry_at: Option<i64>,
    },
    Yielded(Option<i64>),
}

impl Activity {
    fn sample(stats: &TorrentStats) -> Option<(u64, u64)> {
        if stats.finished {
            return None;
        }
        Some((stats.live.as_ref()?.snapshot.fetched_bytes, stats.progress_bytes))
    }

    fn observe(&mut self, stats: Option<&TorrentStats>, now: i64) {
        let Some(bytes) = stats.and_then(Self::sample) else {
            *self = Self::Idle;
            return;
        };
        match self {
            Self::Tracking {
                bytes: previous,
                since,
                confirmed,
                retry_at,
                ..
            } if *previous == bytes && now >= *since => {
                let idle = now.saturating_sub(*since);
                if idle >= RECOVERY_SECS {
                    retry_at.get_or_insert(now);
                    let connected = stats
                        .and_then(|stats| stats.live.as_ref())
                        .is_some_and(|live| live.snapshot.peer_stats.live > 0);
                    let stalled = !connected || idle >= YIELD_SECS;
                    if stalled && !*confirmed {
                        *retry_at = Some(now);
                    }
                    *confirmed = stalled;
                }
            }
            _ => {
                *self = Self::Tracking {
                    bytes,
                    since: now,
                    confirmed: false,
                    attempts: 0,
                    retry_at: None,
                }
            }
        }
    }

    pub fn retry_at(&self) -> Option<i64> {
        match self {
            Self::Tracking {
                confirmed: true, retry_at, ..
            } => *retry_at,
            Self::Yielded(at) => *at,
            _ => None,
        }
    }

    pub fn attempts(&self) -> u32 {
        match self {
            Self::Tracking {
                confirmed: true, attempts, ..
            } => *attempts,
            _ => 0,
        }
    }

    fn should_yield(&self, now: i64) -> bool {
        self.stalled_since().is_some_and(|since| now.saturating_sub(since) >= YIELD_SECS)
    }

    pub fn reserve_recovery(&mut self, now: i64) -> bool {
        let Self::Tracking { retry_at: Some(at), .. } = self else { return false };
        if now < *at {
            return false;
        }
        *at = now + RETRY_SECS;
        true
    }

    pub fn still_stalled(&self, stats: &TorrentStats) -> bool {
        matches!(self, Self::Tracking { bytes, retry_at: Some(_), .. } if Self::sample(stats) == Some(*bytes))
    }

    pub fn record_recovery(&mut self) {
        if let Self::Tracking { attempts, .. } = self {
            *attempts = attempts.saturating_add(1);
        }
    }

    pub fn recovering(&self) -> bool {
        matches!(self, Self::Tracking { retry_at: Some(_), .. })
    }

    pub fn stalled_since(&self) -> Option<i64> {
        match self {
            Self::Tracking { since, confirmed: true, .. } => Some(*since),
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
        Slot::Queued(Some(WaitReason::PausedWhileWatching))
    } else if matches!(entry.activity, Activity::Yielded(Some(at)) if now < at) {
        Slot::Queued(Some(WaitReason::Stalled))
    } else {
        match admission.admit(&root_of(&entry.record.download_dir), progress.remaining()) {
            Ok(()) => Slot::Active,
            Err(reason) => Slot::Queued(reason.or(entry.activity.stalled_since().map(|_| WaitReason::Stalled))),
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
    let mut last_yielding = None;
    for entry in &mut line {
        if entry.slot != Slot::Active {
            continue;
        }
        let sample = entry.engine.as_ref().map(|view| view.stats.as_ref());
        let protected = entry.has_leases() || prebuffering.contains(&entry.record.info_hash);
        entry.activity.observe(sample.filter(|_| !protected), now);
        if entry.activity.should_yield(now) {
            last_yielding = last_yielding.max(Some(entry.queue_rank));
        } else {
            last_active = last_active.max(Some(entry.queue_rank));
        }
    }
    line.sort_by_key(|entry| {
        let retry = matches!(entry.activity, Activity::Yielded(_));
        let rank = if retry {
            last_active.unwrap_or(entry.queue_rank).max(entry.queue_rank)
        } else {
            entry.queue_rank
        };
        let wraps = retry && last_yielding.is_some_and(|last| entry.queue_rank <= last);
        (
            entry.activity.should_yield(now),
            wraps,
            rank,
            retry,
            entry.queue_rank,
            entry.record.added_at,
        )
    });
    for entry in line {
        let protected = prebuffering.contains(&entry.record.info_hash);
        entry.slot = slot(entry, settings, &mut admission, now, protected, paused);
        match entry.slot {
            Slot::Active if !matches!(entry.activity, Activity::Yielded(_)) => {}
            Slot::Queued(_) if paused => entry.activity = Activity::Idle,
            Slot::Queued(_) if entry.activity.stalled_since().is_some() => entry.activity = Activity::Yielded(Some(now + RETRY_SECS)),
            Slot::Queued(_) if matches!(entry.activity, Activity::Yielded(_)) => {
                entry.activity = Activity::Yielded(entry.activity.retry_at().filter(|at| now < *at));
            }
            _ => entry.activity = Activity::Idle,
        }
    }
}
