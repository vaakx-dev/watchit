use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tokio::task::AbortHandle;
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

use super::record::{Choice, Pick};
use super::{Entry, TransferEvent, Transfers};
use crate::library;
use crate::quality::Quality;
use crate::readiness::Verdict;
use crate::search::{Candidate, LocalHints, quality_label};
use crate::title_id::TitleId;

const PREBUFFER_READY_BYTES: u64 = 16 * 1024 * 1024;
const PREBUFFER_READY_RATIO: f64 = 0.10;
const MAX_PREBUFFER_ATTEMPTS: usize = 3;
const PREBUFFER_STALL_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "torrents/")]
pub enum PrebufferState {
    Idle,
    Searching,
    Buffering,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct PrebufferSource {
    pub info_hash: String,
    pub file_index: Option<usize>,
    pub quality_label: Option<String>,
    pub size_bytes: Option<u64>,
    pub same_season_pack: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct PrebufferStatus {
    pub title_id: String,
    pub state: PrebufferState,
    pub progress: f64,
    pub buffered_bytes: u64,
    pub total_bytes: u64,
    pub ready_for_instant_play: bool,
    pub source: Option<PrebufferSource>,
    pub error: Option<String>,
}

struct ActivePrebuffer {
    series: String,
    source: Option<PrebufferSource>,
    error: Option<String>,
    task: Option<AbortHandle>,
}

impl ActivePrebuffer {
    fn current(&self) -> bool {
        self.task.as_ref().is_some_and(|task| task.id() == tokio::task::id())
    }
}

struct ActiveSnapshot {
    source: Option<PrebufferSource>,
    error: Option<String>,
    running: bool,
}

#[derive(Default)]
pub struct Prebuffers {
    active: Mutex<HashMap<String, ActivePrebuffer>>,
    control: tokio::sync::Mutex<()>,
}

impl Prebuffers {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, ActivePrebuffer>> {
        self.active.lock().expect("prebuffers lock")
    }

    pub fn hashes(&self) -> HashSet<String> {
        self.lock()
            .values()
            .filter_map(|item| item.source.as_ref().map(|source| source.info_hash.clone()))
            .collect()
    }

    pub fn contains_hash(&self, info_hash: &str) -> bool {
        self.lock()
            .values()
            .any(|item| item.source.as_ref().is_some_and(|source| source.info_hash == info_hash))
    }

    pub fn claim(&self, info_hash: &str, file_index: usize) {
        self.lock().retain(|_, item| {
            let matches = item
                .source
                .as_ref()
                .is_some_and(|source| source.info_hash == info_hash && source.file_index.is_none_or(|idx| idx == file_index));
            if matches && let Some(task) = item.task.take() {
                task.abort();
            }
            !matches
        });
    }

    fn snapshot(&self, title_id: &str) -> Option<ActiveSnapshot> {
        let active = self.lock();
        let item = active.get(title_id)?;
        Some(ActiveSnapshot {
            source: item.source.clone(),
            error: item.error.clone(),
            running: item.task.is_some(),
        })
    }

    fn stale_titles_for_other_series(&self, title_id: &str, series: &str) -> Vec<String> {
        self.lock()
            .iter()
            .filter(|(known_title, item)| known_title.as_str() != title_id && item.series != series)
            .map(|(known_title, _)| known_title.clone())
            .collect()
    }

    fn start_if_idle(&self, title_id: &str, series: String, spawn: impl FnOnce() -> AbortHandle) {
        let mut active = self.lock();
        if active.get(title_id).is_some_and(|item| item.task.is_some()) {
            return;
        }
        active.insert(
            title_id.to_owned(),
            ActivePrebuffer {
                series,
                source: None,
                error: None,
                task: Some(spawn()),
            },
        );
    }

    fn finish_current(&self, title_id: &str, error: Option<String>) {
        let mut active = self.lock();
        if let Some(item) = active.get_mut(title_id).filter(|item| item.current()) {
            item.error = error;
            item.task = None;
        }
    }

    fn set_source_if_current(&self, title_id: &str, source: Option<PrebufferSource>) -> bool {
        let mut active = self.lock();
        let Some(item) = active.get_mut(title_id).filter(|item| item.current()) else {
            return false;
        };
        item.source = source;
        true
    }

    fn remove(&self, title_id: &str) -> Option<ActivePrebuffer> {
        self.lock().remove(title_id)
    }

    fn keys(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }
}

fn select_candidates(candidates: &[Candidate], is_failed: impl Fn(&str) -> bool, limit: usize) -> Vec<&Candidate> {
    let mut seen = HashSet::new();
    candidates
        .iter()
        .filter(|candidate| {
            candidate.is_usable()
                && !is_failed(&candidate.result.info_hash)
                && seen.insert(&candidate.result.info_hash)
        })
        .take(limit)
        .collect()
}

fn is_ready_for_instant_play(buffered: u64, total: u64, verdict: Verdict) -> bool {
    if total > 0 && buffered >= total {
        return true;
    }
    if verdict == Verdict::Ready && buffered > 0 {
        return true;
    }
    if total == 0 {
        return false;
    }
    let ratio = buffered as f64 / total as f64;
    buffered >= PREBUFFER_READY_BYTES || ratio >= PREBUFFER_READY_RATIO
}

fn status_from_entry(title_id: &str, entry: &Entry, file_index: Option<usize>, source: Option<PrebufferSource>) -> PrebufferStatus {
    let progress = entry.progress();
    let target = file_index
        .and_then(|idx| entry.files.iter().find(|file| file.index == idx))
        .or_else(|| entry.files.iter().find(|file| file.title_id.as_deref() == Some(title_id)))
        .or_else(|| entry.files.first());

    let (buffered_bytes, total_bytes) = match target {
        Some(file) => {
            let have = progress
                .per_file
                .iter()
                .find(|(idx, _)| *idx == file.index)
                .map_or(0, |(_, bytes)| *bytes);
            (have, file.size_bytes)
        }
        None => (progress.downloaded_bytes, progress.size_bytes),
    };
    let ratio = if total_bytes == 0 {
        0.0
    } else {
        (buffered_bytes as f64 / total_bytes as f64).min(1.0)
    };
    if let Some(error) = super::snapshot::failure(entry, &progress).or_else(|| entry.file_error.clone()) {
        return PrebufferStatus {
            title_id: title_id.to_owned(),
            state: PrebufferState::Failed,
            progress: ratio,
            buffered_bytes,
            total_bytes,
            ready_for_instant_play: false,
            source,
            error: Some(error),
        };
    }
    let ready = is_ready_for_instant_play(buffered_bytes, total_bytes, entry.readiness.current.state);
    PrebufferStatus {
        title_id: title_id.to_owned(),
        state: if ready { PrebufferState::Ready } else { PrebufferState::Buffering },
        progress: ratio,
        buffered_bytes,
        total_bytes,
        ready_for_instant_play: ready,
        source,
        error: None,
    }
}

fn idle_status(title_id: &str) -> PrebufferStatus {
    PrebufferStatus {
        title_id: title_id.to_owned(),
        state: PrebufferState::Idle,
        progress: 0.0,
        buffered_bytes: 0,
        total_bytes: 0,
        ready_for_instant_play: false,
        source: None,
        error: None,
    }
}

impl Transfers {
    pub fn local_hints(&self, title: &TitleId) -> LocalHints {
        let id = title.to_string();
        let wanted_series = title.series();
        let entries = self.entries();
        let mut hints = LocalHints::default();
        for entry in entries.values() {
            if entry.failed() || entry.relocation.is_some() {
                continue;
            }
            let has_exact_file = entry.files.iter().any(|file| file.title_id.as_deref() == Some(id.as_str()));
            if has_exact_file && entry.progress().downloaded_bytes > 0 {
                hints.cached_hashes.insert(entry.record.info_hash.clone());
            }
            if let Some(series) = wanted_series
                && entry.handle.is_some()
                && !entry.available.is_empty()
                && TitleId::parse(&entry.record.title_id).is_ok_and(|parsed| parsed.imdb_id() == series)
            {
                hints.active_pack_hashes.insert(entry.record.info_hash.clone());
            }
        }
        hints
    }

    pub fn prebuffer_status(&self, raw_title_id: &str) -> AppResult<PrebufferStatus> {
        let title_id = TitleId::parse(raw_title_id)?.to_string();
        if let Some(status) = self.active_prebuffer_status(&title_id) {
            return Ok(status);
        }
        Ok(self.ready_local_prebuffer_status(&title_id).unwrap_or_else(|| idle_status(&title_id)))
    }

    fn active_prebuffer_status(&self, title_id: &str) -> Option<PrebufferStatus> {
        let ActiveSnapshot { source, error, running } = self.prebuffers.snapshot(title_id)?;
        if error.is_some() {
            return Some(PrebufferStatus {
                state: PrebufferState::Failed,
                source,
                error,
                ..idle_status(title_id)
            });
        }
        if let Some(source) = source {
            let entries = self.entries();
            if let Some(entry) = entries.get(&source.info_hash) {
                let status = status_from_entry(title_id, entry, source.file_index, Some(source));
                if status.state != PrebufferState::Failed || !running {
                    return Some(status);
                }
            }
        }
        let state = if running { PrebufferState::Searching } else { PrebufferState::Idle };
        Some(PrebufferStatus {
            state,
            ..idle_status(title_id)
        })
    }

    fn ready_local_prebuffer_status(&self, title_id: &str) -> Option<PrebufferStatus> {
        let entries = self.entries();
        for entry in entries.values() {
            let Some(file) = entry.files.iter().find(|file| file.title_id.as_deref() == Some(title_id)) else {
                continue;
            };
            let source = PrebufferSource {
                info_hash: entry.record.info_hash.clone(),
                file_index: Some(file.index),
                quality_label: Some(
                    crate::search::quality_label(crate::release::video::resolution(&format!("{} {}", entry.record.name, file.name))).to_owned(),
                ),
                size_bytes: Some(file.size_bytes),
                same_season_pack: entry.available.len() > 1,
                name: file.name.clone(),
            };
            let status = status_from_entry(title_id, entry, Some(file.index), Some(source));
            if status.ready_for_instant_play {
                return Some(status);
            }
        }
        None
    }

    pub async fn start_prebuffer(self: &Arc<Self>, raw_title_id: &str, quality: Quality) -> AppResult<PrebufferStatus> {
        let parsed = TitleId::parse(raw_title_id)?;
        let title_id = parsed.to_string();
        let series = parsed.imdb_id().to_owned();
        let _control = self.prebuffers.control.lock().await;

        let existing_status = self.prebuffer_status(&title_id)?;
        if matches!(
            existing_status.state,
            PrebufferState::Searching | PrebufferState::Buffering | PrebufferState::Ready
        ) {
            return Ok(existing_status);
        }

        for stale in self.prebuffers.stale_titles_for_other_series(&title_id, &series) {
            self.cancel_prebuffer_locked(&stale).await?;
        }

        self.prebuffers.start_if_idle(&title_id, series, || {
            let transfers = Arc::clone(self);
            let target = title_id.clone();
            tokio::spawn(async move {
                let result = transfers.run_prebuffer(parsed, quality).await;
                transfers
                    .prebuffers
                    .finish_current(&target, result.err().map(|error| error.message));
            })
            .abort_handle()
        });
        self.prebuffer_status(&title_id)
    }

    async fn run_prebuffer(self: &Arc<Self>, title: TitleId, quality: Quality) -> AppResult<()> {
        let title_id = title.to_string();
        let mut attempted = HashSet::new();
        let mut last_error = AppError::not_found("No streamable source found for next episode.");
        for local in library::local_files(self, &title_id) {
            if self.search.is_failed(&local.info_hash) || !attempted.insert(local.info_hash.clone()) {
                continue;
            }
            let source = PrebufferSource {
                info_hash: local.info_hash,
                file_index: Some(local.file_index),
                quality_label: Some(local.quality_label),
                size_bytes: Some(local.size_bytes),
                same_season_pack: true,
                name: local.name,
            };
            match self.try_source(&title_id, source).await {
                Ok(()) => return Ok(()),
                Err(error) => last_error = error,
            }
            if attempted.len() >= MAX_PREBUFFER_ATTEMPTS {
                return Err(last_error);
            }
        }
        let hints = self.local_hints(&title);
        let found = self.search.ranked_with_hints(&title, &quality, &hints).await?;
        let attempts = select_candidates(
            &found.candidates,
            |hash| self.search.is_failed(hash) || attempted.contains(hash),
            MAX_PREBUFFER_ATTEMPTS - attempted.len(),
        );
        for candidate in attempts {
            let result = &candidate.result;
            let source = PrebufferSource {
                info_hash: result.info_hash.clone(),
                file_index: result.file_index,
                quality_label: Some(quality_label(result.resolution).to_owned()),
                size_bytes: result.size_bytes,
                same_season_pack: hints.active_pack_hashes.contains(&result.info_hash),
                name: result.name.clone(),
            };
            match self.try_source(&title_id, source).await {
                Ok(()) => return Ok(()),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    async fn try_source(self: &Arc<Self>, title_id: &str, source: PrebufferSource) -> AppResult<()> {
        let hash = source.info_hash.clone();
        let index = source.file_index;
        if !self.prebuffers.set_source_if_current(title_id, Some(source)) {
            return Ok(());
        }
        let Err(error) = self.buffer_source(title_id, &hash, index).await else {
            return Ok(());
        };
        if !self.prebuffers.set_source_if_current(title_id, None) {
            return Ok(());
        }
        if self.entries().contains_key(&hash) && error.status != axum::http::StatusCode::NOT_FOUND {
            self.search.mark_failed(&hash);
        }
        self.release_prebuffer(hash, index).await?;
        Err(error)
    }

    async fn buffer_source(self: &Arc<Self>, title_id: &str, hash: &str, index: Option<usize>) -> AppResult<()> {
        let pick = Pick::files_or(title_id, index.map(|index| vec![index]), Choice::Main);
        self.add_prebuffer(hash, pick).await?;
        self.wait_for_metadata(hash, PREBUFFER_STALL_TIMEOUT).await?;
        if let Some(index) = index
            && self.select_prebuffer_file(hash, index)?
        {
            self.persist(hash).await?;
        }
        let mut events = self.subscribe();
        let mut deadline = tokio::time::Instant::now() + PREBUFFER_STALL_TIMEOUT;
        let mut received = 0;
        loop {
            let status = {
                let entries = self.entries();
                let entry = entries.get(hash).ok_or_else(|| AppError::not_found("Transfer was removed."))?;
                status_from_entry(title_id, entry, index, None)
            };
            if let Some(error) = status.error {
                return Err(AppError::bad_gateway(error));
            }
            if status.ready_for_instant_play {
                return Ok(());
            }
            if status.buffered_bytes > received {
                received = status.buffered_bytes;
                deadline = tokio::time::Instant::now() + PREBUFFER_STALL_TIMEOUT;
            }
            let changed = async {
                loop {
                    match events.recv().await {
                        Ok(TransferEvent::Changed(transfer)) if transfer.info_hash == hash => break,
                        Ok(TransferEvent::Removed { id }) if id == hash => break,
                        Err(_) => break,
                        _ => {}
                    }
                }
            };
            tokio::time::timeout_at(deadline, changed)
                .await
                .map_err(|_| AppError::bad_gateway("Prebuffering stalled."))?;
        }
    }

    async fn release_prebuffer(self: &Arc<Self>, hash: String, index: Option<usize>) -> AppResult<()> {
        if let Some(entry) = self.entries().get_mut(&hash)
            && entry.prebuffer_file == index
            && !self.prebuffers.contains_hash(&hash)
        {
            entry.prebuffer_file = None;
        }
        let transfers = Arc::clone(self);
        tokio::spawn(async move { transfers.release_unused(&hash, None).await })
            .await
            .map_err(AppError::internal)?
    }

    pub async fn cancel_prebuffer(self: &Arc<Self>, raw_title_id: &str) -> AppResult<()> {
        let title_id = TitleId::parse(raw_title_id)?.to_string();
        let _control = self.prebuffers.control.lock().await;
        self.cancel_prebuffer_locked(&title_id).await
    }

    async fn cancel_prebuffer_locked(self: &Arc<Self>, title_id: &str) -> AppResult<()> {
        let Some(item) = self.prebuffers.remove(title_id) else {
            return Ok(());
        };
        if let Some(task) = item.task {
            task.abort();
        }
        if let Some(source) = item.source {
            self.release_prebuffer(source.info_hash, source.file_index).await?;
        }
        Ok(())
    }

    pub async fn clear_prebuffers(self: &Arc<Self>) -> AppResult<()> {
        let _control = self.prebuffers.control.lock().await;
        for key in self.prebuffers.keys() {
            self.cancel_prebuffer_locked(&key).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::transfers::model::Kind;
    use crate::transfers::{FileRecord, Record};

    fn stream_entry(size_bytes: u64, error: Option<&str>) -> Entry {
        Entry::new(
            Record {
                info_hash: "a".repeat(40),
                name: "Breaking.Bad.S01E02.1080p".to_owned(),
                title_id: "tt0903747:1:2".to_owned(),
                kind: Kind::Stream,
                paused: false,
                added_at: 10,
                last_used_at: 10,
                uploaded_bytes: 0,
                seeded_seconds: 0,
                isolated: true,
                trackers: crate::engine::Trackers::Public(Vec::new()),
                error: error.map(str::to_owned),
                picks: Vec::new(),
                notify_when_ready: false,
                pinned: false,
                download_dir: PathBuf::from("D:\\Media\\Torrents"),
            },
            vec![FileRecord {
                index: 0,
                name: "Breaking.Bad.S01E02.1080p.mkv".to_owned(),
                size_bytes,
                title_id: Some("tt0903747:1:2".to_owned()),
            }],
        )
    }

    #[test]
    fn instant_play_readiness_thresholds_work() {
        assert!(!is_ready_for_instant_play(0, 1_000_000_000, Verdict::Waiting));
        assert!(!is_ready_for_instant_play(10 * 1024 * 1024, 1_000_000_000, Verdict::Waiting));
        assert!(is_ready_for_instant_play(PREBUFFER_READY_BYTES, 1_000_000_000, Verdict::Waiting));
        assert!(is_ready_for_instant_play(150_000_000, 1_000_000_000, Verdict::Waiting));
        assert!(is_ready_for_instant_play(4 * 1024 * 1024, 1_000_000_000, Verdict::Ready));
        assert!(is_ready_for_instant_play(500, 500, Verdict::Unknown));
    }

    #[test]
    fn status_from_entry_reports_buffering_and_failed() {
        let buffering = stream_entry(1_000_000_000, None);
        let status = status_from_entry("tt0903747:1:2", &buffering, Some(0), None);
        assert_eq!(status.state, PrebufferState::Buffering);
        assert!(!status.ready_for_instant_play);

        let failed = stream_entry(1_000_000_000, Some("no peers"));
        let status = status_from_entry("tt0903747:1:2", &failed, Some(0), None);
        assert_eq!(status.state, PrebufferState::Failed);
        assert_eq!(status.error.as_deref(), Some("no peers"));
    }

    #[test]
    fn engine_failure_ends_buffering_even_after_partial_progress() {
        let mut entry = stream_entry(1000, None);
        entry.engine = Some(crate::transfers::engine_view::EngineView {
            stats: Arc::new(librqbit::TorrentStats {
                state: librqbit::TorrentStatsState::Error,
                file_progress: vec![200],
                error: Some("storage unavailable".into()),
                progress_bytes: 200,
                uploaded_bytes: 0,
                total_bytes: 1000,
                finished: false,
                live: None,
            }),
            only_files: None,
            limits: Default::default(),
        });
        let status = status_from_entry("tt0903747:1:2", &entry, Some(0), None);
        assert_eq!(status.state, PrebufferState::Failed);
        assert!(!status.ready_for_instant_play);
        assert_eq!(status.error.as_deref(), Some("storage unavailable"));
    }

    #[test]
    fn prebuffers_tracks_protected_hashes() {
        let prebuffers = Prebuffers::default();
        prebuffers.lock().insert(
            "tt0903747:1:2".to_owned(),
            ActivePrebuffer {
                series: "tt0903747".to_owned(),
                source: Some(PrebufferSource {
                    info_hash: "hash_next".to_owned(),
                    file_index: Some(1),
                    quality_label: None,
                    size_bytes: None,
                    same_season_pack: true,
                    name: "Episode 2".to_owned(),
                }),
                error: None,
                task: None,
            },
        );
        assert!(prebuffers.contains_hash("hash_next"));
        assert!(!prebuffers.contains_hash("other"));
        assert!(prebuffers.hashes().contains("hash_next"));

        prebuffers.claim("hash_next", 2);
        assert!(prebuffers.contains_hash("hash_next"));
        prebuffers.claim("hash_next", 1);
        assert!(!prebuffers.contains_hash("hash_next"));
    }

    #[test]
    fn select_candidates_skips_failed_dead_and_cam_sources() {
        use crate::search::{SourceHealth, TorrentResult, Traits};

        let make = |hash: &str, seeders: Option<u32>, cam: bool| Candidate {
            result: TorrentResult {
                info_hash: hash.to_owned(),
                file_index: Some(0),
                name: hash.to_owned(),
                filename: None,
                resolution: None,
                hdr: Vec::new(),
                video_codec: None,
                audio: None,
                size_bytes: Some(1_000_000_000),
                seeders,
                site: None,
                languages: Vec::new(),
                season_pack: false,
                quality_label: "1080p".to_owned(),
                health: SourceHealth::Fast,
                summary: "Fast 1080p".to_owned(),
                recommended_reason: None,
                tags: Vec::new(),
            },
            traits: Traits {
                dolby_vision_without_fallback: false,
                remux: false,
                disc_image: false,
                cam,
                three_d: false,
            },
            trackers: Vec::new(),
        };

        let candidates = vec![
            make("failed_top", Some(120), false),
            make("dead_zero", Some(0), false),
            make("cam_rip", Some(80), true),
            make("healthy_1", Some(60), false),
            make("healthy_2", Some(40), false),
            make("healthy_3", Some(20), false),
            make("healthy_4", Some(10), false),
        ];

        let chosen: Vec<&str> = select_candidates(&candidates, |hash| hash == "failed_top", MAX_PREBUFFER_ATTEMPTS)
            .into_iter()
            .map(|candidate| candidate.result.info_hash.as_str())
            .collect();
        assert_eq!(chosen, vec!["healthy_1", "healthy_2", "healthy_3"]);
    }
}
