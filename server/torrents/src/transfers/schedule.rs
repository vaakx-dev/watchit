use std::collections::{BTreeSet, HashSet};
use std::future::Future;
use std::io::SeekFrom;
use std::sync::Arc;
use std::time::{Duration, Instant};

use librqbit::TorrentStatsState;
use librqbit::limits::LimitsConfig;
use tokio::io::AsyncSeekExt;

use super::entry::Entry;
use super::evict::{self, EvictPolicy, STREAM_CACHE_BUDGET_BYTES};
use super::{Transfers, now, store};
use crate::bandwidth;
use crate::engine::{self, Handle};
use crate::queue;
use crate::readiness::contiguous::{contiguous_from, geometry};

const TICK: Duration = Duration::from_secs(1);
const SAVE_INTERVAL: Duration = Duration::from_secs(15);
const WATCHED_INTERVAL: Duration = Duration::from_secs(30);

enum Action {
    Pause(Handle),
    Resume(Handle),
    Recover(String, Handle),
    SelectFiles(Handle, HashSet<usize>),
    Limit(Handle, LimitsConfig),
    Evict(String),
    Release(String),
}

fn update_discovery(entry: &Entry, handle: &Handle, stats: &librqbit::TorrentStats) {
    if entry.activity.stalled_since().is_none() && handle.live().is_some_and(|live| live.has_pending_downloads()) {
        handle.cancel_peer_discovery();
    } else {
        handle.request_peer_discovery_if_stalled(stats);
    }
}

impl Transfers {
    pub async fn run_scheduler(self: &Arc<Self>, stopping: impl Future<Output = ()>) {
        tokio::pin!(stopping);
        let mut last = Instant::now();
        let mut next_save = last + SAVE_INTERVAL;
        let mut next_watched_check = last;
        loop {
            tokio::select! {
                _ = &mut stopping => break,
                _ = tokio::time::sleep(TICK) => {}
                _ = self.wake.notified() => {}
            }
            let elapsed = last.elapsed();
            last = Instant::now();
            self.refresh_engine().await;
            self.finish_replacements().await;
            self.sweep_pending_deletions().await;
            self.account(elapsed);
            let watched_ids = if last >= next_watched_check {
                next_watched_check = last + WATCHED_INTERVAL;
                self.load_watched_ids(self.settings().auto_remove_watched).await
            } else {
                HashSet::new()
            };
            self.reconcile(watched_ids, now()).await;
            self.sample_readiness(elapsed).await;
            self.emit_changes();
            self.import_finished();
            if last >= next_save {
                next_save = last + SAVE_INTERVAL;
                self.persist_all().await;
            }
        }
        for entry in self.entries().values_mut() {
            entry.clear_recovery();
        }
        self.persist_all().await;
    }

    fn account(&self, elapsed: Duration) {
        for entry in self.entries().values_mut() {
            let progress = entry.progress();
            let Some(uploaded) = progress.stats.as_ref().map(|stats| stats.uploaded_bytes) else {
                continue;
            };
            let delta = if uploaded >= entry.live_uploaded {
                uploaded - entry.live_uploaded
            } else {
                uploaded
            };
            entry.live_uploaded = uploaded;
            entry.record.uploaded_bytes += delta;
            if matches!(progress.engine_state(), Some(TorrentStatsState::Error)) {
                self.search.mark_failed(&entry.record.info_hash);
            } else if progress.finished() {
                self.search.clear_failed(&entry.record.info_hash);
            }
            if progress.is_live() && progress.finished() {
                entry.seeding_millis += elapsed.as_millis() as u64;
                entry.record.seeded_seconds += entry.seeding_millis / 1000;
                entry.seeding_millis %= 1000;
            }
        }
    }

    pub async fn persist_all(&self) {
        let guard = self.persistence.clone().lock_owned().await;
        let pending: Vec<store::PendingSave> = {
            let entries = self.entries();
            entries
                .values()
                .filter(|entry| entry.needs_save())
                .map(Entry::pending_save)
                .collect()
        };
        if pending.is_empty() {
            return;
        }
        let result = self
            .db
            .run(move |conn| {
                let outcome = store::save_batch(conn, &pending);
                Ok((guard, pending, outcome))
            })
            .await;
        match result {
            Ok((_guard, saved, Ok(()))) => {
                let mut entries = self.entries();
                for item in saved {
                    if let Some(entry) = entries.get_mut(&item.record.info_hash) {
                        entry.mark_saved(item.record, item.files);
                    }
                }
            }
            Ok((_, _, Err(error))) | Err(error) => {
                tracing::warn!(%error, "could not save transfers");
            }
        }
    }

    fn plan(&self, watched_ids: &HashSet<String>, current_time: i64) -> Vec<Action> {
        let settings = self.settings();
        let prebuffering = self.prebuffers.hashes();
        let mut entries = self.entries();
        let mut actions = Vec::new();
        for (hash, entry) in entries.iter_mut() {
            if entry.expire_leases(current_time) && entry.released() && entry.handle.is_none() {
                actions.push(Action::Release(hash.clone()));
            }
        }
        let used = queue::used_by_drive(&entries);
        let background = self.bandwidth.background();
        queue::assign_slots(&mut entries, &settings, used, current_time, &prebuffering, background == bandwidth::Background::Paused);
        let limits = bandwidth::steer_background(&entries, background);
        actions.extend(limits.into_iter().map(|(handle, limits)| Action::Limit(handle, limits)));

        for entry in entries.values_mut() {
            if !entry.activity.recovering() {
                entry.stop_recovery();
            }
            let (Some(handle), Some(view)) = (entry.handle.clone(), entry.engine.as_ref()) else {
                continue;
            };
            if entry.recovery.is_some() && entry.activity.still_stalled(&view.stats) {
                update_discovery(entry, &handle, &view.stats);
            }
            let progress = entry.progress();
            let engine = progress.engine_state();
            if matches!(engine, Some(TorrentStatsState::Initializing { .. } | TorrentStatsState::Error)) {
                continue;
            }
            let wanted: BTreeSet<usize> = queue::wanted_files(entry, &progress);
            if view.only_files.as_ref() != Some(&wanted) {
                actions.push(Action::SelectFiles(handle.clone(), wanted.into_iter().collect()));
            }
            match (engine, entry.slot.runs()) {
                (Some(TorrentStatsState::Live), false) => actions.push(Action::Pause(handle)),
                (Some(TorrentStatsState::Paused), true) => actions.push(Action::Resume(handle)),
                (Some(TorrentStatsState::Live), true) if entry.activity.reserve_recovery(current_time) => {
                    actions.push(Action::Recover(entry.record.info_hash.clone(), handle));
                }
                _ => {}
            }
        }

        let candidates = evict::candidates(&entries, &prebuffering, watched_ids);
        let policy = EvictPolicy {
            disk_budget_bytes: settings.disk_budget_bytes,
            stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
            auto_remove_watched: settings.auto_remove_watched,
            now: current_time,
        };
        let evictions = evict::plan_evictions(&candidates, &policy);
        actions.extend(evictions.into_iter().map(Action::Evict));
        actions
    }

    async fn recover(&self, hash: &str, handle: Handle) -> anyhow::Result<()> {
        let _mutation = self.mutation(hash).await;
        if self.prebuffers.contains_hash(hash) || self.bandwidth.background() == bandwidth::Background::Paused {
            return Ok(());
        }
        let stats = handle.stats();
        let file = {
            let entries = self.entries();
            let Some(entry) = entries.get(hash) else { return Ok(()) };
            if entry.slot != queue::Slot::Active
                || entry.record.paused
                || entry.relocation.is_some()
                || entry.readers > 0
                || entry.has_leases()
                || !entry.handle.as_ref().is_some_and(|current| Arc::ptr_eq(current, &handle))
                || !entry.activity.still_stalled(&stats)
            {
                return Ok(());
            }
            queue::wanted_files(entry, &entry.progress()).into_iter().find(|index| !entry.file_complete(*index))
        };
        let Some(file) = file else { return Ok(()) };
        let Some(layout) = geometry(&handle, file) else { return Ok(()) };
        let Some(gap) = contiguous_from(&self.session, &handle, &layout, 0) else { return Ok(()) };
        if gap >= layout.file_len {
            return Ok(());
        }
        let mut priority = handle.clone().stream(file).await?;
        priority.seek(SeekFrom::Start(gap)).await?;
        let stats = handle.stats();
        if let Some(entry) = self.entries().get_mut(hash)
            && entry.activity.still_stalled(&stats)
            && entry.handle.as_ref().is_some_and(|current| Arc::ptr_eq(current, &handle))
        {
            entry.recovery = Some(Box::new(priority));
            update_discovery(entry, &handle, &stats);
            if entry.activity.stalled_since().is_some() {
                entry.activity.record_recovery();
            }
        }
        Ok(())
    }

    pub(super) async fn reconcile(&self, watched_ids: HashSet<String>, current_time: i64) {
        self.steer_bandwidth().await;
        let actions = self.plan(&watched_ids, current_time);
        let acted = !actions.is_empty();
        for action in actions {
            let outcome = match action {
                Action::Pause(handle) if engine::is_live(&handle) => self.session.pause(&handle).await,
                Action::Resume(handle) if engine::is_paused(&handle) => self.session.unpause(&handle).await,
                Action::Pause(_) | Action::Resume(_) => Ok(()),
                Action::Recover(hash, handle) => self.recover(&hash, handle).await,
                Action::SelectFiles(handle, files) => self.session.update_only_files(&handle, &files).await,
                Action::Limit(handle, limits) => {
                    handle.set_ratelimits(limits);
                    Ok(())
                }
                Action::Release(hash) => self.release_unused(&hash, None).await.map_err(anyhow::Error::from),
                Action::Evict(hash) => match self.evict(&hash, &watched_ids).await {
                    Ok(removed) => {
                        if removed {
                            self.notify_followed();
                        }
                        Ok(())
                    }
                    Err(error) => Err(anyhow::anyhow!(error.message)),
                },
            };
            if let Err(error) = outcome {
                tracing::warn!(error = format!("{error:#}"), "transfer scheduling step failed");
            }
        }
        if acted {
            self.refresh_engine().await;
        }
    }
}
