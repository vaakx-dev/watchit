use std::collections::HashSet;
use std::sync::Arc;

use librqbit::TorrentStatsState;
use watchit_core::{AppError, AppResult};

use super::Transfers;
use super::add::valid_info_hash;
use super::entry::Entry;
use super::evict::is_evictable;
use super::model::{Kind, Transfer};
use crate::locations::busy;

pub struct Change {
    pub paused: Option<bool>,
    pub kind: Option<Kind>,
    pub notify_when_ready: Option<bool>,
    pub queue_position: Option<u32>,
}

impl Transfers {
    pub async fn change(self: &Arc<Self>, id: &str, change: Change) -> AppResult<Transfer> {
        let info_hash = valid_info_hash(id)?;
        let _mutation = self.mutation(&info_hash).await;
        self.change_locked(info_hash, change, None).await
    }

    pub(super) async fn change_locked(
        self: &Arc<Self>,
        info_hash: String,
        change: Change,
        notification: Option<super::notification::DownloadAction>,
    ) -> AppResult<Transfer> {
        let (refetch, restart) = {
            let mut entries = self.entries();
            let entry = entries.get_mut(&info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
            if let Some(kind) = change.kind {
                entry.record.kind = entry.record.kind.max(kind);
            }
            if let Some(notify) = change.notify_when_ready {
                entry.record.notify_when_ready = notify;
            }
            let resume = change.paused == Some(false);
            if let Some(paused) = change.paused {
                if entry.notification_paused && notification.is_none() {
                    entry.sent = None;
                }
                entry.notification_paused = notification == Some(super::notification::DownloadAction::Pause);
                entry.record.paused = paused;
                entry.clear_recovery();
                if paused && let Some(task) = entry.resolving.take() {
                    task.abort();
                }
            }
            let refetch = resume && entry.handle.is_none();
            if refetch {
                entry.record.error = None;
            }
            let restart = entry
                .handle
                .clone()
                .filter(|_| resume && matches!(entry.progress().engine_state(), Some(TorrentStatsState::Error)));
            (refetch, restart)
        };
        if change.paused == Some(false) {
            self.search.clear_failed(&info_hash);
        }
        self.persist(&info_hash).await?;
        if let Some(position) = change.queue_position {
            self.move_in_queue(&info_hash, position).await?;
        }
        if refetch {
            self.fetch_metadata(&info_hash);
        }
        if let Some(handle) = restart {
            self.session
                .unpause(&handle)
                .await
                .map_err(|error| AppError::internal(format!("{error:#}")))?;
        }
        self.wake();
        self.transfer(&info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))
    }

    pub async fn pause_all(self: &Arc<Self>) -> AppResult<usize> {
        let active: Vec<String> = {
            let entries = self.entries();
            entries
                .iter()
                .filter(|(_, entry)| !entry.record.paused)
                .map(|(hash, _)| hash.clone())
                .collect()
        };
        let mut paused = 0usize;
        for info_hash in active {
            if self
                .change(
                    &info_hash,
                    Change {
                        paused: Some(true),
                        kind: None,
                        notify_when_ready: None,
                        queue_position: None,
                    },
                )
                .await
                .is_ok()
            {
                paused += 1;
            }
        }
        Ok(paused)
    }

    pub async fn remove(&self, id: &str, delete_files: bool) -> AppResult<()> {
        let info_hash = valid_info_hash(id)?;
        let removed = self
            .remove_if(&info_hash, delete_files, |entry| {
                if entry.relocation.is_some() {
                    return Err(busy());
                }
                Ok(true)
            })
            .await?;
        if !removed {
            return Err(AppError::not_found("Transfer not found."));
        }
        Ok(())
    }

    pub(super) async fn hold_stream(&self, id: &str, lease: String, now: i64) -> AppResult<()> {
        let hash = valid_info_hash(id)?;
        let _mutation = self.mutation(&hash).await;
        let mut entries = self.entries();
        let entry = entries.get_mut(&hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
        let resume = entry.released();
        entry.hold_lease(lease, now);
        if resume {
            self.wake();
        }
        Ok(())
    }

    pub async fn release_stream(&self, id: &str, lease: &str) -> AppResult<()> {
        let hash = valid_info_hash(id)?;
        self.release_unused(&hash, Some(lease)).await
    }

    pub(super) async fn release_unused(&self, hash: &str, lease: Option<&str>) -> AppResult<()> {
        self.remove_if(hash, false, |entry| {
            if let Some(lease) = lease
                && !entry.release_lease(lease)
            {
                return Ok(false);
            }
            self.wake();
            Ok(entry.released() && entry.handle.is_none() && !super::evict::protected(entry, self.prebuffers.contains_hash(hash)))
        })
        .await?;
        Ok(())
    }

    pub async fn evict(&self, info_hash: &str, watched_ids: &HashSet<String>) -> AppResult<bool> {
        let auto_remove_watched = self.settings().auto_remove_watched;
        self.evict_with_watched_policy(info_hash, auto_remove_watched, watched_ids).await
    }

    pub async fn evict_for_clean(&self, info_hash: &str, watched_ids: &HashSet<String>) -> AppResult<bool> {
        self.evict_with_watched_policy(info_hash, true, watched_ids).await
    }

    async fn evict_with_watched_policy(&self, info_hash: &str, allow_watched_downloads: bool, watched_ids: &HashSet<String>) -> AppResult<bool> {
        self.remove_if(info_hash, true, |entry| {
            Ok(is_evictable(
                entry,
                self.prebuffers.contains_hash(info_hash),
                allow_watched_downloads,
                watched_ids,
            ))
        })
        .await
    }

    pub(super) async fn remove_if(
        &self,
        info_hash: &str,
        delete_files: bool,
        eligible: impl FnOnce(&mut Entry) -> AppResult<bool>,
    ) -> AppResult<bool> {
        let _mutation = self.mutation(info_hash).await;
        self.remove_locked(info_hash, delete_files, |entries| match entries.get_mut(info_hash) {
            Some(entry) => eligible(entry),
            None => Ok(false),
        })
        .await
    }

    pub(super) async fn remove_locked(
        &self,
        info_hash: &str,
        delete_files: bool,
        eligible: impl FnOnce(&mut std::collections::HashMap<String, Entry>) -> AppResult<bool>,
    ) -> AppResult<bool> {
        let persistence = self.persistence.lock().await;
        if !eligible(&mut self.entries())? {
            return Ok(false);
        }
        let hash = info_hash.to_owned();
        self.db.run(move |conn| super::store::delete(conn, &hash)).await?;
        let entry = {
            let mut entries = self.entries();
            let Some(mut entry) = entries.remove(info_hash) else { return Ok(false) };
            entry.clear_recovery();
            for other in entries.values_mut() {
                other.replacements.remove(info_hash);
            }
            entry
        };
        drop(persistence);
        if let Some(task) = entry.resolving {
            task.abort();
        }
        self.resolved.notify_waiters();
        self.emit_removed(info_hash);
        self.wake();
        let download_dir = self.settings().download_dir().to_path_buf();
        let cleanup_targets = if delete_files {
            super::cleanup::collect_targets(entry.handle.as_ref(), &entry.library, &download_dir)
        } else {
            Vec::new()
        };
        if let Some(handle) = entry.handle {
            self.session
                .delete(handle.id().into(), delete_files)
                .await
                .map_err(|error| AppError::internal(format!("Transfer removed, but engine cleanup failed: {error:#}")))?;
        }
        if delete_files {
            Transfers::unlink_library(entry.library, &download_dir).await;
            self.cleanup_or_defer(cleanup_targets).await;
        }
        Ok(true)
    }

    pub async fn resume_for_playback(self: &Arc<Self>, info_hash: &str) -> AppResult<()> {
        let paused = self.entries().get(info_hash).is_some_and(|entry| entry.record.paused);
        if paused {
            self.change(
                info_hash,
                Change {
                    paused: Some(false),
                    kind: None,
                    queue_position: None,
                    notify_when_ready: None,
                },
            )
            .await?;
        }
        Ok(())
    }
}
