use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::task::AbortHandle;
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

use super::model::Kind;
use super::record::{Choice, Pick};
use super::{Entry, Transfers, now};
use crate::library;
use crate::quality::Quality;
use crate::readiness::Verdict;
use crate::search::{Candidate, LocalHints, quality_label};
use crate::title_id::TitleId;

const PREBUFFER_READY_BYTES: u64 = 16 * 1024 * 1024;
const PREBUFFER_READY_RATIO: f64 = 0.10;
const MAX_PREBUFFER_ATTEMPTS: usize = 3;
const PREBUFFER_RESOLVE_TIMEOUT: Duration = Duration::from_secs(12);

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
    series: Option<String>,
    info_hash: Option<String>,
    file_index: Option<usize>,
    created_transfer: bool,
    source: Option<PrebufferSource>,
    error: Option<String>,
    task: Option<AbortHandle>,
}

#[derive(Default)]
pub struct Prebuffers {
    active: Mutex<HashMap<String, ActivePrebuffer>>,
}

impl Prebuffers {
    pub fn hashes(&self) -> HashSet<String> {
        self.active
            .lock()
            .expect("prebuffers lock")
            .values()
            .filter_map(|item| item.info_hash.clone())
            .collect()
    }

    pub fn contains_hash(&self, info_hash: &str) -> bool {
        self.active
            .lock()
            .expect("prebuffers lock")
            .values()
            .any(|item| item.info_hash.as_deref() == Some(info_hash))
    }

    pub fn claim(&self, info_hash: &str, file_index: usize) {
        let mut active = self.active.lock().expect("prebuffers lock");
        active.retain(|_, item| {
            let matches = item.info_hash.as_deref() == Some(info_hash)
                && item.file_index.is_none_or(|idx| idx == file_index);
            if matches && let Some(task) = item.task.take() {
                task.abort();
            }
            !matches
        });
    }
}

fn select_candidates(
    candidates: &[Candidate],
    is_failed: impl Fn(&str) -> bool,
    limit: usize,
) -> Vec<&Candidate> {
    candidates
        .iter()
        .filter(|candidate| {
            candidate.result.seeders != Some(0)
                && !candidate.traits.cam
                && !is_failed(&candidate.result.info_hash)
        })
        .take(limit)
        .collect()
}

fn series_of(title: &TitleId) -> Option<String> {
    match title {
        TitleId::Title(id) => Some(id.clone()),
        TitleId::Episode { series, .. } => Some(series.clone()),
    }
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
    if let Some(error) = &entry.record.error {
        return PrebufferStatus {
            title_id: title_id.to_owned(),
            state: PrebufferState::Failed,
            progress: ratio,
            buffered_bytes,
            total_bytes,
            ready_for_instant_play: false,
            source,
            error: Some(error.clone()),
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
            if entry.record.error.is_some() || entry.relocation.is_some() {
                continue;
            }
            let has_exact_file = entry.files.iter().any(|file| file.title_id.as_deref() == Some(id.as_str()));
            if has_exact_file && entry.progress().downloaded_bytes > 0 {
                hints.cached_hashes.insert(entry.record.info_hash.clone());
            }
            if let Some(series) = wanted_series
                && entry.handle.is_some()
                && !entry.available.is_empty()
                && TitleId::parse(&entry.record.title_id)
                    .ok()
                    .and_then(|parsed| series_of(&parsed))
                    .as_deref()
                    == Some(series)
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
        let (info_hash, file_index, source, error) = {
            let active = self.prebuffers.active.lock().expect("prebuffers lock");
            let item = active.get(title_id)?;
            (item.info_hash.clone(), item.file_index, item.source.clone(), item.error.clone())
        };
        if let Some(error) = error {
            return Some(PrebufferStatus {
                title_id: title_id.to_owned(),
                state: PrebufferState::Failed,
                progress: 0.0,
                buffered_bytes: 0,
                total_bytes: 0,
                ready_for_instant_play: false,
                source,
                error: Some(error),
            });
        }
        let Some(hash) = info_hash else {
            return Some(PrebufferStatus {
                title_id: title_id.to_owned(),
                state: PrebufferState::Searching,
                progress: 0.0,
                buffered_bytes: 0,
                total_bytes: 0,
                ready_for_instant_play: false,
                source,
                error: None,
            });
        };
        let entries = self.entries();
        Some(match entries.get(&hash) {
            Some(entry) => status_from_entry(title_id, entry, file_index, source),
            None => idle_status(title_id),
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
                    crate::search::quality_label(crate::release::video::resolution(&format!("{} {}", entry.record.name, file.name)))
                        .to_owned(),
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
        let series = series_of(&parsed);

        let existing_status = self.prebuffer_status(&title_id)?;
        if matches!(
            existing_status.state,
            PrebufferState::Searching | PrebufferState::Buffering | PrebufferState::Ready
        ) {
            return Ok(existing_status);
        }

        let stale_titles: Vec<String> = self
            .prebuffers
            .active
            .lock()
            .expect("prebuffers lock")
            .iter()
            .filter(|(known_title, item)| *known_title != &title_id && item.series != series)
            .map(|(known_title, _)| known_title.clone())
            .collect();
        for stale in stale_titles {
            let _ = self.cancel_prebuffer(&stale).await;
        }

        {
            let mut active = self.prebuffers.active.lock().expect("prebuffers lock");
            active.insert(
                title_id.clone(),
                ActivePrebuffer {
                    series,
                    info_hash: None,
                    file_index: None,
                    created_transfer: false,
                    source: None,
                    error: None,
                    task: None,
                },
            );
        }

        let transfers = Arc::clone(self);
        let target_id = title_id.clone();
        let task = tokio::spawn(async move {
            if let Err(error) = transfers.run_prebuffer(parsed, quality).await {
                let mut active = transfers.prebuffers.active.lock().expect("prebuffers lock");
                if let Some(item) = active.get_mut(&target_id) {
                    item.error = Some(error.message);
                    item.task = None;
                }
            }
        });
        {
            let mut active = self.prebuffers.active.lock().expect("prebuffers lock");
            if let Some(item) = active.get_mut(&title_id) {
                item.task = Some(task.abort_handle());
            }
        }
        self.prebuffer_status(&title_id)
    }

    async fn run_prebuffer(self: &Arc<Self>, title: TitleId, quality: Quality) -> AppResult<()> {
        let title_id = title.to_string();
        if let Some(local) = library::local_files(self, &title_id).into_iter().next() {
            return self.attach_local_prebuffer(&title_id, local).await;
        }
        let hints = self.local_hints(&title);
        let found = self.search.ranked_with_hints(&title, &quality, &hints).await?;
        let attempts: Vec<Candidate> = select_candidates(
            &found.candidates,
            |hash| self.search.is_failed(hash),
            MAX_PREBUFFER_ATTEMPTS,
        )
        .into_iter()
        .cloned()
        .collect();
        if attempts.is_empty() {
            return Err(AppError::not_found("No streamable source found for next episode."));
        }
        let mut last_error = AppError::not_found("No streamable source found for next episode.");
        for candidate in attempts {
            match self.try_prebuffer_candidate(&title_id, &candidate, &hints).await {
                Ok(()) => return Ok(()),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    async fn attach_local_prebuffer(&self, title_id: &str, local: library::LocalFile) -> AppResult<()> {
        if self.select_prebuffer_file(&local.info_hash, local.file_index)? {
            let _ = self.persist(&local.info_hash).await;
        }
        let source = PrebufferSource {
            info_hash: local.info_hash.clone(),
            file_index: Some(local.file_index),
            quality_label: Some(local.quality_label),
            size_bytes: Some(local.size_bytes),
            same_season_pack: true,
            name: local.name,
        };
        let mut active = self.prebuffers.active.lock().expect("prebuffers lock");
        if let Some(item) = active.get_mut(title_id) {
            item.info_hash = Some(local.info_hash);
            item.file_index = Some(local.file_index);
            item.created_transfer = false;
            item.source = Some(source);
            item.task = None;
        }
        drop(active);
        self.wake();
        Ok(())
    }

    async fn try_prebuffer_candidate(
        self: &Arc<Self>,
        title_id: &str,
        candidate: &Candidate,
        hints: &LocalHints,
    ) -> AppResult<()> {
        let hash = candidate.result.info_hash.clone();
        let already_exists = self.entries().contains_key(&hash);
        let pick = Pick::files_or(title_id, candidate.result.file_index.map(|idx| vec![idx]), Choice::Main);
        if let Err(error) = self.add(&hash, pick, Kind::Stream, false).await {
            self.search.mark_failed(&hash);
            return Err(error);
        }
        if let Some(entry) = self.entries().get_mut(&hash) {
            entry.record.last_used_at = now();
            if let Some(idx) = candidate.result.file_index {
                entry.prebuffer_file = Some(idx);
            }
        }
        let source = PrebufferSource {
            info_hash: hash.clone(),
            file_index: candidate.result.file_index,
            quality_label: Some(quality_label(candidate.result.resolution).to_owned()),
            size_bytes: candidate.result.size_bytes,
            same_season_pack: hints.active_pack_hashes.contains(&hash),
            name: candidate.result.name.clone(),
        };
        if let Some(item) = self.prebuffers.active.lock().expect("prebuffers lock").get_mut(title_id) {
            item.info_hash = Some(hash.clone());
            item.file_index = candidate.result.file_index;
            item.created_transfer = !already_exists;
            item.source = Some(source);
        }
        self.wake();
        match self.wait_for_metadata(&hash, PREBUFFER_RESOLVE_TIMEOUT).await {
            Ok(_) => {
                if let Some(item) = self.prebuffers.active.lock().expect("prebuffers lock").get_mut(title_id) {
                    item.task = None;
                }
                self.wake();
                Ok(())
            }
            Err(error) => {
                self.rollback_failed_candidate(title_id, &hash, candidate.result.file_index, already_exists).await;
                Err(error)
            }
        }
    }

    async fn rollback_failed_candidate(&self, title_id: &str, hash: &str, file_index: Option<usize>, already_exists: bool) {
        self.search.mark_failed(hash);
        if let Some(item) = self.prebuffers.active.lock().expect("prebuffers lock").get_mut(title_id) {
            item.info_hash = None;
            item.file_index = None;
            item.created_transfer = false;
            item.source = None;
        }
        if let Some(entry) = self.entries().get_mut(hash)
            && entry.prebuffer_file == file_index
        {
            entry.prebuffer_file = None;
        }
        if !already_exists {
            let _ = self.evict(hash, &HashSet::new()).await;
        }
    }

    pub async fn cancel_prebuffer(&self, raw_title_id: &str) -> AppResult<()> {
        let title_id = TitleId::parse(raw_title_id)?.to_string();
        let removed = self.prebuffers.active.lock().expect("prebuffers lock").remove(&title_id);
        let Some(item) = removed else { return Ok(()) };
        if let Some(task) = item.task {
            task.abort();
        }
        if let Some(hash) = item.info_hash {
            let should_evict = {
                let mut entries = self.entries();
                if let Some(entry) = entries.get_mut(&hash) {
                    if entry.prebuffer_file == item.file_index {
                        entry.prebuffer_file = None;
                    }
                    item.created_transfer
                        && entry.record.kind == Kind::Stream
                        && entry.readers == 0
                        && entry.relocation.is_none()
                } else {
                    false
                }
            };
            if should_evict {
                let _ = self.evict(&hash, &HashSet::new()).await;
            } else {
                self.wake();
            }
        }
        Ok(())
    }

    pub async fn clear_prebuffers(&self) -> AppResult<()> {
        let keys: Vec<String> = self
            .prebuffers
            .active
            .lock()
            .expect("prebuffers lock")
            .keys()
            .cloned()
            .collect();
        for key in keys {
            self.cancel_prebuffer(&key).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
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
                trackers: Vec::new(),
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
    fn prebuffers_tracks_protected_hashes() {
        let prebuffers = Prebuffers::default();
        prebuffers.active.lock().expect("lock").insert(
            "tt0903747:1:2".to_owned(),
            ActivePrebuffer {
                series: Some("tt0903747".to_owned()),
                info_hash: Some("hash_next".to_owned()),
                file_index: Some(1),
                created_transfer: true,
                source: None,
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
