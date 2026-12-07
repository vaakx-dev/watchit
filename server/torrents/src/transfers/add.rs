use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use watchit_core::{AppError, AppResult};

const RESOLVE_TIMEOUT: Duration = Duration::from_secs(60);

use super::entry::Entry;
use super::model::{Kind, Transfer};
use super::pick;
use super::record::{Choice, Pick, Record};
use super::{Transfers, now};
use crate::engine::{self, AddRequest, Metadata};
use crate::queue;

pub fn valid_info_hash(value: &str) -> AppResult<String> {
    let hash = value.to_ascii_lowercase();
    if hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err(AppError::bad_request("Invalid info hash."))
    }
}

fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { "torrent".to_owned() } else { trimmed.to_owned() }
}

fn output_folder(download_dir: PathBuf, metadata: &Metadata) -> PathBuf {
    if metadata.files.len() > 1 {
        download_dir.join(folder_name(&metadata.name))
    } else {
        download_dir
    }
}

impl Transfers {
    pub async fn add(self: &Arc<Self>, info_hash: &str, pick: Pick, kind: Kind, notify_when_ready: bool) -> AppResult<Transfer> {
        let info_hash = valid_info_hash(info_hash)?;
        let trackers = self.search.trackers(&info_hash);
        let existing = {
            let mut entries = self.entries();
            match entries.get_mut(&info_hash) {
                Some(entry) => {
                    entry.record.kind = entry.record.kind.max(kind);
                    entry.record.notify_when_ready |= notify_when_ready;
                    entry.record.last_used_at = now();
                    if entry.record.trackers.is_empty() {
                        entry.record.trackers = trackers;
                    }
                    if entry.handle.is_some() {
                        let resolved = pick::resolve(&[pick], &entry.available, &entry.record.name, &[]);
                        if kind == Kind::Stream
                            && let Some(focus) = resolved
                                .iter()
                                .find(|file| crate::release::files::is_video(&file.name))
                                .map(|file| file.index)
                        {
                            entry.focus = Some(focus);
                        }
                        for file in resolved {
                            if !entry.files.iter().any(|known| known.index == file.index) {
                                entry.files.push(file);
                            }
                        }
                        entry.files.sort_by_key(|file| file.index);
                    } else {
                        entry.record.picks.push(pick);
                    }
                    true
                }
                None => {
                    let record = Record {
                        info_hash: info_hash.clone(),
                        name: info_hash.clone(),
                        title_id: pick.title_id.clone(),
                        kind,
                        paused: false,
                        added_at: now(),
                        last_used_at: now(),
                        uploaded_bytes: 0,
                        seeded_seconds: 0,
                        trackers,
                        error: None,
                        download_dir: self.settings().torrents_folder(),
                        picks: vec![pick],
                        notify_when_ready,
                        pinned: false,
                    };
                    let mut entry = Entry::new(record, Vec::new());
                    entry.queue_rank = queue::next_rank(&entries);
                    entries.insert(info_hash.clone(), entry);
                    false
                }
            }
        };
        self.persist(&info_hash).await?;
        if !existing {
            self.fetch_metadata(&info_hash);
        }
        self.wake();
        self.transfer(&info_hash).ok_or_else(|| AppError::not_found("Transfer was removed."))
    }

    pub async fn add_magnet(
        self: &Arc<Self>,
        uri: &str,
        title_id: Option<String>,
        kind: Kind,
        notify_when_ready: bool,
    ) -> AppResult<Transfer> {
        let parsed = engine::parse_magnet(uri)?;
        let info_hash = parsed.info_hash;
        let mut trackers = parsed.trackers;
        for tracker in self.search.trackers(&info_hash) {
            if !trackers.iter().any(|existing| existing == &tracker) {
                trackers.push(tracker);
            }
        }
        let title = title_id.unwrap_or_else(|| format!("magnet:{info_hash}"));
        let choice = match kind {
            Kind::Stream => Choice::Main,
            Kind::Download => Choice::All,
        };
        let pick = Pick { title_id: title, choice };
        let initial_name = parsed.name.unwrap_or_else(|| info_hash.clone());
        let existing = self.insert_or_merge_entry(&info_hash, initial_name, pick, kind, notify_when_ready, trackers);
        self.persist(&info_hash).await?;
        if !existing {
            self.fetch_metadata(&info_hash);
        }
        self.wake();
        self.transfer(&info_hash).ok_or_else(|| AppError::not_found("Transfer was removed."))
    }

    pub async fn add_torrent_bytes(
        self: &Arc<Self>,
        raw: Bytes,
        title_id: Option<String>,
        kind: Kind,
        notify_when_ready: bool,
    ) -> AppResult<Transfer> {
        let (info_hash, metadata) = engine::parse_torrent_bytes(&self.session, raw)
            .await
            .map_err(|error| AppError::bad_request(format!("Invalid torrent file: {error:#}")))?;
        let title = title_id.unwrap_or_else(|| format!("magnet:{info_hash}"));
        let choice = match kind {
            Kind::Stream => Choice::Main,
            Kind::Download => Choice::All,
        };
        let pick = Pick { title_id: title, choice };
        let trackers = self.search.trackers(&info_hash);
        let existing = self.insert_or_merge_entry(&info_hash, metadata.name.clone(), pick, kind, notify_when_ready, trackers);
        self.persist(&info_hash).await?;
        let needs_attach = !existing || self.entries().get(&info_hash).is_some_and(|entry| entry.handle.is_none());
        if needs_attach {
            self.attach(&info_hash, metadata).await?;
        }
        self.wake();
        self.transfer(&info_hash).ok_or_else(|| AppError::not_found("Transfer was removed."))
    }

    fn insert_or_merge_entry(
        &self,
        info_hash: &str,
        initial_name: String,
        pick: Pick,
        kind: Kind,
        notify_when_ready: bool,
        trackers: Vec<String>,
    ) -> bool {
        let mut entries = self.entries();
        match entries.get_mut(info_hash) {
            Some(entry) => {
                entry.record.kind = entry.record.kind.max(kind);
                entry.record.notify_when_ready |= notify_when_ready;
                entry.record.last_used_at = now();
                for tracker in trackers {
                    if !entry.record.trackers.iter().any(|existing| existing == &tracker) {
                        entry.record.trackers.push(tracker);
                    }
                }
                if entry.handle.is_some() {
                    let resolved = pick::resolve(&[pick], &entry.available, &entry.record.name, &[]);
                    for file in resolved {
                        if !entry.files.iter().any(|known| known.index == file.index) {
                            entry.files.push(file);
                        }
                    }
                    entry.files.sort_by_key(|file| file.index);
                } else {
                    entry.record.picks.push(pick);
                }
                true
            }
            None => {
                let record = Record {
                    info_hash: info_hash.to_owned(),
                    name: initial_name,
                    title_id: pick.title_id.clone(),
                    kind,
                    paused: false,
                    added_at: now(),
                    last_used_at: now(),
                    uploaded_bytes: 0,
                    seeded_seconds: 0,
                    trackers,
                    error: None,
                    download_dir: self.settings().torrents_folder(),
                    picks: vec![pick],
                    notify_when_ready,
                    pinned: false,
                };
                let mut entry = Entry::new(record, Vec::new());
                entry.queue_rank = queue::next_rank(&entries);
                entries.insert(info_hash.to_owned(), entry);
                false
            }
        }
    }

    pub fn fetch_metadata(self: &Arc<Self>, info_hash: &str) {
        if let Some(entry) = self.entries().get_mut(info_hash) {
            entry.record.error = None;
        }
        let transfers = Arc::clone(self);
        let hash = info_hash.to_owned();
        let task = tokio::spawn(async move {
            let trackers = transfers
                .entries()
                .get(&hash)
                .map(|entry| entry.record.trackers.clone())
                .unwrap_or_default();
            let outcome = match tokio::time::timeout(RESOLVE_TIMEOUT, engine::resolve(&transfers.session, &hash, &trackers)).await {
                Ok(Ok(metadata)) => transfers.attach(&hash, metadata).await,
                Ok(Err(error)) => Err(AppError::internal(format!("{error:#}"))),
                Err(_) => Err(AppError::internal("Timed out while fetching torrent metadata.")),
            };
            if let Err(error) = outcome {
                transfers.fail(&hash, error.message).await;
            }
        });
        if let Some(entry) = self.entries().get_mut(info_hash) {
            entry.resolving = Some(task.abort_handle());
        }
    }

    async fn fail(&self, info_hash: &str, message: String) {
        self.search.mark_failed(info_hash);
        if let Some(entry) = self.entries().get_mut(info_hash) {
            entry.record.error = Some(message);
            entry.resolving = None;
        }
        let _ = self.persist(info_hash).await;
        self.resolved.notify_waiters();
        self.wake();
    }

    async fn attach(self: &Arc<Self>, info_hash: &str, metadata: Metadata) -> AppResult<()> {
        let request = {
            let mut entries = self.entries();
            let Some(entry) = entries.get_mut(info_hash) else { return Ok(()) };
            entry.record.name = metadata.name.clone();
            entry.files = pick::resolve(&entry.record.picks, &metadata.files, &metadata.name, &entry.files);
            entry.record.picks.clear();
            if entry.files.is_empty() {
                return Err(AppError::not_found("No files in this torrent match the request."));
            }
            AddRequest {
                output_folder: output_folder(entry.record.download_dir.clone(), &metadata),
                only_files: entry.files.iter().map(|file| file.index).collect(),
                paused: entry.record.paused || entry.record.kind == Kind::Download,
                trackers: entry.record.trackers.clone(),
            }
        };
        let handle = engine::add_resolved(&self.session, &metadata, request)
            .await
            .map_err(|error| AppError::internal(format!("{error:#}")))?;
        let attached = match self.entries().get_mut(info_hash) {
            Some(entry) => {
                entry.attach(handle.clone(), metadata.files);
                if !entry.record.picks.is_empty() {
                    entry.files = pick::resolve(&entry.record.picks, &entry.available, &entry.record.name, &entry.files);
                    entry.record.picks.clear();
                }
                entry.resolving = None;
                entry.record.error = None;
                true
            }
            None => false,
        };
        if !attached {
            let _ = self.session.delete(handle.id().into(), true).await;
            return Ok(());
        }
        self.persist(info_hash).await?;
        self.resolved.notify_waiters();
        self.wake();
        Ok(())
    }
}
