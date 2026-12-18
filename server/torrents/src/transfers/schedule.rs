use std::collections::{BTreeSet, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use librqbit::TorrentStatsState;
use librqbit::limits::LimitsConfig;

use super::entry::Entry;
use super::evict::{self, EvictPolicy, STREAM_CACHE_BUDGET_BYTES};
use super::{Transfers, now, store};
use crate::bandwidth;
use crate::engine::{self, Handle};
use crate::queue;

const TICK: Duration = Duration::from_secs(1);
const SAVE_INTERVAL: Duration = Duration::from_secs(15);
const WATCHED_INTERVAL: Duration = Duration::from_secs(30);

enum Action {
    Pause(Handle),
    Resume(Handle),
    SelectFiles(Handle, HashSet<usize>),
    Limit(Handle, LimitsConfig),
    Evict(String),
    Release(String),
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

        for entry in entries.values() {
            let (Some(handle), Some(view)) = (entry.handle.clone(), entry.engine.as_ref()) else {
                continue;
            };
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

    pub(super) async fn reconcile(&self, watched_ids: HashSet<String>, current_time: i64) {
        self.steer_bandwidth().await;
        let actions = self.plan(&watched_ids, current_time);
        let acted = !actions.is_empty();
        for action in actions {
            let outcome = match action {
                Action::Pause(handle) if engine::is_live(&handle) => self.session.pause(&handle).await,
                Action::Resume(handle) if engine::is_paused(&handle) => self.session.unpause(&handle).await,
                Action::Pause(_) | Action::Resume(_) => Ok(()),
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
        self.emit_changes();
    }
}
