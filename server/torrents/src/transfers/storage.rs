use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

use super::Transfers;
use super::add::valid_info_hash;
use super::evict::{self, Candidate, STREAM_CACHE_BUDGET_BYTES};
use super::model::Kind;
use super::{store, watched};
use crate::locations::{free_bytes, root_of};
use crate::queue::{self, BudgetCheck, BudgetEvaluationInput, PendingDownload, Slot};

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct BudgetCheckRequest {
    #[serde(default)]
    #[ts(optional)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    #[ts(optional)]
    pub info_hash: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub transfer_ids: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct PinStatus {
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct StorageSummary {
    pub stream_cache_bytes: u64,
    pub stream_cache_budget_bytes: u64,
    pub downloads_bytes: u64,
    pub watched_reclaimable_bytes: u64,
    pub watched_reclaimable_count: usize,
    pub pinned_count: usize,
    pub total_transfers: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct StorageCleanResult {
    pub removed_count: usize,
    pub freed_bytes: u64,
    pub storage: StorageSummary,
}

pub fn summarize(candidates: &[Candidate], stream_cache_budget_bytes: u64) -> StorageSummary {
    let mut stream_cache_bytes = 0u64;
    let mut downloads_bytes = 0u64;
    let mut watched_reclaimable_bytes = 0u64;
    let mut watched_reclaimable_count = 0usize;
    let mut pinned_count = 0usize;

    for candidate in candidates {
        match candidate.kind {
            Kind::Stream => stream_cache_bytes += candidate.downloaded_bytes,
            Kind::Download => downloads_bytes += candidate.downloaded_bytes,
        }
        if candidate.pinned {
            pinned_count += 1;
        }
        if candidate.watched_reclaimable() {
            watched_reclaimable_bytes += candidate.downloaded_bytes;
            watched_reclaimable_count += 1;
        }
    }

    StorageSummary {
        stream_cache_bytes,
        stream_cache_budget_bytes,
        downloads_bytes,
        watched_reclaimable_bytes,
        watched_reclaimable_count,
        pinned_count,
        total_transfers: candidates.len(),
    }
}

pub fn clean_targets(candidates: &[Candidate]) -> Vec<(String, u64)> {
    candidates
        .iter()
        .filter(|candidate| candidate.cleanable())
        .map(|candidate| (candidate.info_hash.clone(), candidate.downloaded_bytes))
        .collect()
}

impl Transfers {
    pub async fn set_pinned(self: &Arc<Self>, raw_hash: &str, pinned: bool) -> AppResult<PinStatus> {
        let hash = valid_info_hash(raw_hash)?;
        let mutation = self.mutation(&hash).await;
        if !self.entries().contains_key(&hash) {
            return Err(AppError::not_found("Transfer not found."));
        }
        let transfers = Arc::clone(self);
        self.db
            .run(move |conn| {
                let _mutation = mutation;
                store::set_pinned(conn, &hash, pinned)?;
                if let Some(entry) = transfers.entries().get_mut(&hash) {
                    entry.record.pinned = pinned;
                }
                transfers.emit_changes();
                transfers.wake();
                Ok(PinStatus { pinned })
            })
            .await
    }

    pub(super) async fn load_watched_ids(&self, include_downloads: bool) -> HashSet<String> {
        let prebuffering = self.prebuffers.hashes();
        let mut titles = HashSet::new();
        for entry in self.entries().values() {
            if evict::protected(entry, prebuffering.contains(&entry.record.info_hash)) {
                continue;
            }
            if entry.record.kind == Kind::Download && (!include_downloads || !entry.progress().finished()) {
                continue;
            }
            let (is_episode, ids) = evict::watched_titles(entry);
            if is_episode || entry.record.kind == Kind::Stream {
                titles.extend(ids);
            }
        }
        if titles.is_empty() {
            return HashSet::new();
        }
        self.db.run(move |conn| watched::shared(conn, &titles)).await.unwrap_or_default()
    }

    fn current_candidates(&self, watched_ids: &HashSet<String>) -> Vec<Candidate> {
        let prebuffering = self.prebuffers.hashes();
        let entries = self.entries();
        evict::candidates(&entries, &prebuffering, watched_ids)
    }

    pub async fn storage_summary(&self) -> StorageSummary {
        let watched_ids = self.load_watched_ids(true).await;
        let candidates = self.current_candidates(&watched_ids);
        summarize(&candidates, STREAM_CACHE_BUDGET_BYTES)
    }

    pub fn check_storage_budget(&self, request: BudgetCheckRequest) -> AppResult<BudgetCheck> {
        let settings = self.settings();
        let entries = self.entries();
        let mut target_hashes = HashSet::new();
        let mut target_drive = root_of(&settings.download_dir);
        let mut extra_required_bytes = 0u64;

        if let Some(ids) = request.transfer_ids.filter(|list| !list.is_empty()) {
            let mut matched = Vec::new();
            for raw in ids {
                let hash = valid_info_hash(&raw)?;
                if let Some(entry) = entries.get(&hash) {
                    matched.push(entry);
                }
            }
            let Some(first) = matched.first() else {
                return Err(AppError::not_found("Transfer not found."));
            };
            target_drive = root_of(&first.record.download_dir);
            for entry in matched {
                if root_of(&entry.record.download_dir) == target_drive {
                    target_hashes.insert(entry.record.info_hash.clone());
                }
            }
        } else {
            let size_bytes = request.size_bytes.unwrap_or(0);
            if let Some(raw_hash) = request.info_hash.filter(|value| !value.trim().is_empty()) {
                let hash = valid_info_hash(&raw_hash)?;
                if let Some(entry) = entries.get(&hash) {
                    target_drive = root_of(&entry.record.download_dir);
                    target_hashes.insert(hash);
                    if entry.handle.is_none() {
                        extra_required_bytes = size_bytes.saturating_sub(entry.progress().downloaded_bytes);
                    }
                } else {
                    extra_required_bytes = size_bytes;
                }
            } else {
                extra_required_bytes = size_bytes;
            }
        }

        let used_bytes = queue::used_by_drive(&entries).get(&target_drive).copied().unwrap_or(0);
        let mut pending = Vec::new();
        for entry in entries.values() {
            if root_of(&entry.record.download_dir) != target_drive {
                continue;
            }
            let is_target = target_hashes.contains(&entry.record.info_hash);
            if entry.handle.is_none() {
                continue;
            }
            let progress = entry.progress();
            let include = is_target
                || (entry.record.kind == Kind::Download && !entry.record.paused && !entry.failed() && !progress.finished());
            if !include {
                continue;
            }
            pending.push(PendingDownload {
                info_hash: entry.record.info_hash.clone(),
                remaining_bytes: progress.remaining(),
                active: entry.slot == Slot::Active,
                queue_rank: entry.queue_rank,
                added_at: entry.record.added_at,
            });
        }

        Ok(queue::evaluate_budget(BudgetEvaluationInput {
            drive: target_drive.to_string_lossy().into_owned(),
            used_bytes,
            budget_bytes: settings.disk_budget_bytes,
            free_bytes: free_bytes(&target_drive),
            pending,
            target_hashes,
            extra_required_bytes,
        }))
    }

    pub async fn clean_storage(&self) -> AppResult<StorageCleanResult> {
        let watched_ids = self.load_watched_ids(true).await;
        let targets = clean_targets(&self.current_candidates(&watched_ids));
        let mut removed_count = 0usize;
        let mut freed_bytes = 0u64;

        for (hash, bytes) in targets {
            if self.evict_for_clean(&hash, &watched_ids).await? {
                removed_count += 1;
                freed_bytes += bytes;
            }
        }
        if removed_count > 0 {
            self.notify_followed();
        }
        let storage = summarize(&self.current_candidates(&watched_ids), STREAM_CACHE_BUDGET_BYTES);
        Ok(StorageCleanResult {
            removed_count,
            freed_bytes,
            storage,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn item(hash: &str, kind: Kind, downloaded_bytes: u64) -> Candidate {
        Candidate {
            info_hash: hash.to_owned(),
            kind,
            readers: 0,
            prebuffering: false,
            relocating: false,
            pinned: false,
            unresolved: false,
            errored: false,
            finished: true,
            is_episode: true,
            watched: false,
            last_used_at: 100,
            downloaded_bytes,
            remaining_bytes: 0,
            drive: PathBuf::from("D:\\"),
        }
    }

    #[test]
    fn summarize_and_clean_targets_respect_pins_readers_prebuffers_and_unwatched() {
        let mut idle_stream = item("idle_stream", Kind::Stream, 1_000);
        idle_stream.watched = true;

        let mut active_stream = item("active_stream", Kind::Stream, 2_000);
        active_stream.readers = 1;
        active_stream.watched = true;

        let mut prebuf_stream = item("prebuf_stream", Kind::Stream, 3_000);
        prebuf_stream.prebuffering = true;

        let mut watched_dl = item("watched_dl", Kind::Download, 4_000);
        watched_dl.watched = true;

        let mut pinned_watched_dl = item("pinned_watched_dl", Kind::Download, 5_000);
        pinned_watched_dl.watched = true;
        pinned_watched_dl.pinned = true;

        let mut unwatched_dl = item("unwatched_dl", Kind::Download, 6_000);
        unwatched_dl.watched = false;

        let mut watched_movie_dl = item("watched_movie_dl", Kind::Download, 7_000);
        watched_movie_dl.watched = true;
        watched_movie_dl.is_episode = false;

        let list = [
            idle_stream,
            active_stream,
            prebuf_stream,
            watched_dl,
            pinned_watched_dl,
            unwatched_dl,
            watched_movie_dl,
        ];

        let summary = summarize(&list, STREAM_CACHE_BUDGET_BYTES);
        assert_eq!(summary.stream_cache_bytes, 6_000);
        assert_eq!(summary.stream_cache_budget_bytes, STREAM_CACHE_BUDGET_BYTES);
        assert_eq!(summary.downloads_bytes, 22_000);
        assert_eq!(summary.watched_reclaimable_bytes, 5_000);
        assert_eq!(summary.watched_reclaimable_count, 2);
        assert_eq!(summary.pinned_count, 1);
        assert_eq!(summary.total_transfers, 7);

        let targets = clean_targets(&list);
        assert_eq!(
            targets,
            vec![("idle_stream".to_owned(), 1_000), ("watched_dl".to_owned(), 4_000)]
        );
    }
}
