use std::sync::Arc;

use bytes::Bytes;
use watchit_core::{AppError, AppResult};

use super::entry::Entry;
use super::model::{Kind, Transfer};
use super::pick;
use super::record::{Choice, Pick, Record};
use super::{Transfers, now};
use crate::engine::{self, AddRequest, Metadata, Trackers};
use crate::queue;

pub fn valid_info_hash(value: &str) -> AppResult<String> {
    let hash = value.to_ascii_lowercase();
    if hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err(AppError::bad_request("Invalid info hash."))
    }
}

fn default_pick(info_hash: &str, title_id: Option<String>, kind: Kind) -> Pick {
    let title_id = title_id.unwrap_or_else(|| format!("magnet:{info_hash}"));
    let choice = match kind {
        Kind::Stream => Choice::Main,
        Kind::Download => Choice::All,
    };
    Pick { title_id, choice }
}

enum Owner {
    Persistent,
    Viewer(String),
    Prebuffer,
}

struct Addition {
    info_hash: String,
    name: String,
    pick: Pick,
    kind: Kind,
    notify_when_ready: bool,
    trackers: Trackers,
    owner: Owner,
}

impl Transfers {
    pub async fn add(self: &Arc<Self>, info_hash: &str, pick: Pick, kind: Kind, notify_when_ready: bool) -> AppResult<Transfer> {
        self.add_hash(info_hash, pick, kind, notify_when_ready, Owner::Persistent).await
    }

    pub async fn acquire_stream(self: &Arc<Self>, info_hash: &str, pick: Pick, lease: String, notify_when_ready: bool) -> AppResult<Transfer> {
        self.add_hash(info_hash, pick, Kind::Stream, notify_when_ready, Owner::Viewer(lease))
            .await
    }

    pub(super) async fn add_prebuffer(self: &Arc<Self>, hash: &str, pick: Pick) -> AppResult<Transfer> {
        self.add_hash(hash, pick, Kind::Stream, false, Owner::Prebuffer).await
    }

    async fn add_hash(self: &Arc<Self>, hash: &str, pick: Pick, kind: Kind, notify_when_ready: bool, owner: Owner) -> AppResult<Transfer> {
        let info_hash = valid_info_hash(hash)?;
        let addition = Addition {
            trackers: Trackers::Public(self.search.trackers(&info_hash)),
            name: info_hash.clone(),
            info_hash,
            pick,
            kind,
            notify_when_ready,
            owner,
        };
        self.submit(addition, None).await
    }

    pub async fn add_magnet(self: &Arc<Self>, uri: &str, title_id: Option<String>, kind: Kind, notify_when_ready: bool) -> AppResult<Transfer> {
        let parsed = engine::parse_magnet(uri)?;
        let info_hash = parsed.info_hash;
        let trackers = Trackers::Magnet(parsed.trackers);
        let addition = Addition {
            name: parsed.name.unwrap_or_else(|| info_hash.clone()),
            pick: default_pick(&info_hash, title_id, kind),
            info_hash,
            kind,
            notify_when_ready,
            trackers,
            owner: Owner::Persistent,
        };
        self.submit(addition, None).await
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
        let addition = Addition {
            name: metadata.name.clone(),
            pick: default_pick(&info_hash, title_id, kind),
            trackers: metadata.trackers(self.search.trackers(&info_hash)),
            info_hash,
            kind,
            notify_when_ready,
            owner: Owner::Persistent,
        };
        let transfers = Arc::clone(self);
        tokio::spawn(async move { transfers.submit(addition, Some(metadata)).await })
            .await
            .map_err(AppError::internal)?
    }

    async fn submit(self: &Arc<Self>, addition: Addition, metadata: Option<Metadata>) -> AppResult<Transfer> {
        let hash = addition.info_hash.clone();
        let _mutation = self.mutation(&hash).await;
        let needs_metadata = self.upsert_entry(addition)?;
        match metadata {
            Some(metadata) if needs_metadata => {
                if let Some(task) = self.entries().get_mut(&hash).and_then(|entry| entry.resolving.take()) {
                    task.abort();
                }
                self.complete_metadata(&hash, Ok(metadata)).await?;
            }
            _ => {
                if needs_metadata {
                    self.fetch_metadata(&hash);
                }
                self.persist(&hash).await?;
            }
        }
        self.wake();
        self.transfer(&hash).ok_or_else(|| AppError::not_found("Transfer was removed."))
    }

    fn upsert_entry(&self, addition: Addition) -> AppResult<bool> {
        let Addition {
            info_hash,
            name: initial_name,
            pick,
            kind,
            notify_when_ready,
            trackers,
            owner,
        } = addition;
        let mut entries = self.entries();
        match entries.get_mut(&info_hash) {
            Some(entry) => {
                if entry.relocation.is_some() {
                    return Err(crate::locations::busy());
                }
                let prebuffering = matches!(owner, Owner::Prebuffer);
                match owner {
                    Owner::Persistent => entry.transient_stream = false,
                    Owner::Viewer(lease) => {
                        entry.hold_lease(lease, now());
                    }
                    Owner::Prebuffer => entry.clear_recovery(),
                }
                entry.record.kind = entry.record.kind.max(kind);
                entry.record.notify_when_ready |= notify_when_ready;
                entry.record.last_used_at = now();
                let trackers_changed = entry.record.trackers.update(trackers);
                if entry.handle.is_some() {
                    let resolved = pick::resolve(&[pick], &entry.available, &entry.record.name, &[]);
                    if kind == Kind::Stream
                        && !prebuffering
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
                    Ok(false)
                } else {
                    if trackers_changed && let Some(task) = entry.resolving.take() {
                        task.abort();
                    }
                    if !entry.record.picks.contains(&pick) {
                        entry.record.picks.push(pick);
                    }
                    Ok(true)
                }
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
                    isolated: true,
                    picks: vec![pick],
                    notify_when_ready,
                    pinned: false,
                };
                let mut entry = Entry::new(record, Vec::new());
                entry.queue_rank = queue::next_rank(&entries);
                entry.transient_stream = !matches!(owner, Owner::Persistent);
                if let Owner::Viewer(lease) = owner {
                    entry.hold_lease(lease, now());
                }
                entries.insert(info_hash, entry);
                Ok(true)
            }
        }
    }

    pub fn fetch_metadata(self: &Arc<Self>, info_hash: &str) {
        let mut entries = self.entries();
        let Some(entry) = entries.get_mut(info_hash) else { return };
        if entry.record.paused || entry.handle.is_some() || entry.resolving.is_some() || entry.relocation.is_some() {
            return;
        }
        entry.record.error = None;
        let trackers = entry.record.trackers.clone();
        let handoff = entry.tracker_handoff.get_or_insert_default().clone();
        let discovery = self.discovery.clone();
        let transfers = Arc::clone(self);
        let hash = info_hash.to_owned();
        let task = tokio::spawn(async move {
            let outcome = tokio::select! {
                _ = transfers.session.cancellation_token().cancelled() => return,
                result = tokio::time::timeout(
                    discovery.metadata_timeout,
                    engine::resolve(&transfers.session, &hash, &trackers, &discovery.fallback_trackers, handoff),
                ) => match result {
                    Ok(resolved) => resolved.map_err(|error| AppError::internal(format!("{error:#}"))),
                    Err(_) => Err(AppError::new(
                        axum::http::StatusCode::GATEWAY_TIMEOUT,
                        "Could not fetch torrent details in time. Retry to try again.",
                    )),
                },
            };
            let _mutation = transfers.mutation(&hash).await;
            let current = transfers
                .entries()
                .get(&hash)
                .and_then(|entry| entry.resolving.as_ref().map(|task| task.id()));
            if current == Some(tokio::task::id()) {
                let _ = transfers.complete_metadata(&hash, outcome).await;
            }
        });
        entry.resolving = Some(task.abort_handle());
    }

    pub(super) async fn complete_metadata(&self, hash: &str, outcome: AppResult<Metadata>) -> AppResult<()> {
        let result = match outcome {
            Ok(metadata) => {
                if let Some(entry) = self.entries().get_mut(hash) {
                    metadata.verify(&mut entry.record.trackers);
                }
                self.attach(hash, metadata).await
            }
            Err(error) => Err(error),
        };
        if let Some(entry) = self.entries().get_mut(hash) {
            entry.resolving = None;
            entry.record.error = result.as_ref().err().map(|error| error.message.clone());
        }
        if result.is_err() {
            self.search.mark_failed(hash);
        } else {
            self.search.clear_failed(hash);
        }
        self.resolved.notify_waiters();
        self.wake();
        self.persist(hash).await?;
        result
    }

    async fn attach(&self, info_hash: &str, metadata: Metadata) -> AppResult<()> {
        let (request, files) = {
            let entries = self.entries();
            let entry = entries.get(info_hash).ok_or_else(|| AppError::not_found("Transfer was removed."))?;
            let files = pick::resolve(&entry.record.picks, &metadata.files, &metadata.name, &entry.files);
            if files.is_empty() {
                return Err(AppError::not_found("No files in this torrent match the request."));
            }
            let request = AddRequest {
                output_folder: entry.record.output_folder(&metadata),
                only_files: files.iter().map(|file| file.index).collect(),
                paused: entry.record.paused || entry.record.kind == Kind::Download,
                trackers: entry.record.trackers.clone(),
                tracker_handoff: entry.tracker_handoff.clone(),
            };
            (request, files)
        };
        let handle = engine::add_resolved(&self.session, &metadata, request, &self.discovery.fallback_trackers)
            .await
            .map_err(|error| AppError::internal(format!("{error:#}")))?;
        let mut entries = self.entries();
        let entry = entries.get_mut(info_hash).ok_or_else(|| AppError::not_found("Transfer was removed."))?;
        entry.record.trackers.remember_public_sources(&handle, &self.discovery.fallback_trackers);
        entry.record.name = metadata.name;
        entry.record.picks.clear();
        entry.files = files;
        entry.attach(handle, metadata.files);
        Ok(())
    }
}
