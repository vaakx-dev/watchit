use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use tokio::io::{AsyncRead, AsyncSeek};
use watchit_core::{AppError, AppResult};

use super::pick;
use super::record::{Choice, Pick};
use super::{Transfers, now};
use crate::engine::{Handle, MetadataFile};
use crate::release::episode;
use crate::title_id::TitleId;

const METADATA_WAIT: Duration = Duration::from_secs(10);

pub trait MediaReader: AsyncRead + AsyncSeek + Send + Unpin {}

impl<T: AsyncRead + AsyncSeek + Send + Unpin> MediaReader for T {}

pub struct OpenedFile {
    pub name: String,
    pub len: u64,
    pub reader: Box<dyn MediaReader>,
    pub guard: ReaderGuard,
}

pub struct ReaderGuard {
    transfers: Arc<Transfers>,
    info_hash: String,
    identity: Arc<()>,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        if let Some(entry) = self.transfers.entries().get_mut(&self.info_hash)
            && Arc::ptr_eq(&entry.identity, &self.identity)
        {
            entry.readers = entry.readers.saturating_sub(1);
            entry.record.last_used_at = now();
        }
        self.transfers.wake();
    }
}

fn selected_title_id(record_title_id: &str, path: &str, torrent_name: &str) -> String {
    if let (Ok(parsed), Some(found)) = (TitleId::parse(record_title_id), episode::file_episode(path, torrent_name)) {
        return TitleId::episode(parsed.imdb_id(), found.season, found.episode).to_string();
    }
    record_title_id.to_owned()
}

fn engine_error(error: anyhow::Error) -> AppError {
    AppError::new(StatusCode::BAD_GATEWAY, format!("{error:#}"))
}

struct ReadStart {
    name: String,
    len: u64,
    guard: ReaderGuard,
    changed: bool,
    sync_files: Option<std::collections::HashSet<usize>>,
}

impl Transfers {
    pub async fn wait_for_metadata(&self, info_hash: &str, timeout: Duration) -> AppResult<Handle> {
        let mut identity = None;
        let waiting = tokio::time::timeout(timeout, async {
            loop {
                let resolved = self.resolved.notified();
                tokio::pin!(resolved);
                resolved.as_mut().enable();
                {
                    let entries = self.entries();
                    let entry = entries.get(info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
                    let original = identity.get_or_insert_with(|| Arc::clone(&entry.identity));
                    if !Arc::ptr_eq(original, &entry.identity) {
                        return Err(AppError::not_found("Transfer was removed."));
                    }
                    if let Some(handle) = &entry.handle {
                        return Ok(handle.clone());
                    }
                    if let Some(error) = &entry.record.error {
                        return Err(AppError::new(StatusCode::BAD_GATEWAY, error.clone()));
                    }
                }
                resolved.await;
            }
        });
        waiting
            .await
            .map_err(|_| AppError::new(StatusCode::GATEWAY_TIMEOUT, "Torrent metadata did not arrive in time.").retry_after(5))?
    }

    pub async fn ready_handle(&self, info_hash: &str) -> AppResult<Handle> {
        self.wait_for_metadata(info_hash, METADATA_WAIT).await
    }

    pub async fn file_head(&self, info_hash: &str, index: usize) -> AppResult<(String, u64)> {
        self.ready_handle(info_hash).await?;
        let entries = self.entries();
        let entry = entries.get(info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
        let file = entry
            .available
            .iter()
            .find(|file| file.index == index)
            .ok_or_else(|| AppError::not_found("File not found in torrent."))?;
        Ok((file.path.clone(), file.size_bytes))
    }

    fn ensure_selected_file(entry: &mut super::Entry, index: usize) -> AppResult<(MetadataFile, bool)> {
        let file = entry
            .available
            .iter()
            .find(|file| file.index == index)
            .cloned()
            .ok_or_else(|| AppError::not_found("File not found in torrent."))?;
        let changed = !entry.files.iter().any(|known| known.index == index);
        if changed {
            let title_id = selected_title_id(&entry.record.title_id, &file.path, &entry.record.name);
            let pick = Pick {
                title_id,
                choice: Choice::Files { indexes: vec![index] },
            };
            entry.files = pick::resolve(&[pick], &entry.available, &entry.record.name, &entry.files);
        }
        entry.record.last_used_at = now();
        Ok((file, changed))
    }

    pub fn select_file(&self, info_hash: &str, index: usize) -> AppResult<(MetadataFile, bool)> {
        let (file, changed) = {
            let mut entries = self.entries();
            let entry = entries.get_mut(info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
            let (file, changed) = Self::ensure_selected_file(entry, index)?;
            entry.focus = Some(index);
            if entry.prebuffer_file == Some(index) {
                entry.prebuffer_file = None;
            }
            (file, changed)
        };
        self.prebuffers.claim(info_hash, index);
        self.wake();
        Ok((file, changed))
    }

    pub fn select_prebuffer_file(&self, info_hash: &str, index: usize) -> AppResult<bool> {
        let changed = {
            let mut entries = self.entries();
            let entry = entries.get_mut(info_hash).ok_or_else(|| AppError::not_found("Transfer not found."))?;
            let (_, changed) = Self::ensure_selected_file(entry, index)?;
            entry.prebuffer_file = Some(index);
            changed
        };
        self.wake();
        Ok(changed)
    }

    fn start_reading(self: &Arc<Self>, info_hash: &str, index: usize) -> AppResult<ReadStart> {
        let (file, changed) = self.select_file(info_hash, index)?;
        let (sync_files, identity) = {
            let mut entries = self.entries();
            let Some(entry) = entries.get_mut(info_hash) else {
                return Err(AppError::not_found("Transfer not found."));
            };
            entry.clear_recovery();
            entry.readers += 1;
            let progress = entry.progress();
            let wanted = crate::queue::wanted_files(entry, &progress);
            let missing_in_engine = entry
                .engine
                .as_ref()
                .and_then(|view| view.only_files.as_ref())
                .is_none_or(|only| !only.contains(&index));
            (
                (changed || missing_in_engine).then(|| wanted.into_iter().collect()),
                Arc::clone(&entry.identity),
            )
        };
        Ok(ReadStart {
            name: file.path,
            len: file.size_bytes,
            guard: ReaderGuard {
                transfers: Arc::clone(self),
                info_hash: info_hash.to_owned(),
                identity,
            },
            changed,
            sync_files,
        })
    }

    pub fn disk_path(&self, handle: &Handle, index: usize) -> AppResult<PathBuf> {
        let relative = handle
            .with_metadata(|metadata| metadata.file_infos.get(index).map(|info| info.relative_filename.clone()))
            .map_err(engine_error)?
            .ok_or_else(|| AppError::not_found("File not found in torrent."))?;
        Ok(handle.output_folder().join(relative))
    }

    pub fn complete_file(&self, info_hash: &str, index: usize) -> bool {
        self.entries().get(info_hash).is_some_and(|entry| entry.file_complete(index))
    }

    pub async fn open_file(self: &Arc<Self>, info_hash: &str, index: usize) -> AppResult<OpenedFile> {
        let handle = self.ready_handle(info_hash).await?;
        let mutation = self.mutation(info_hash).await;
        if !self.entries().get(info_hash).and_then(|entry| entry.handle.as_ref()).is_some_and(|current| Arc::ptr_eq(current, &handle)) {
            return Err(AppError::not_found("Transfer was removed."));
        }
        let ReadStart {
            name,
            len,
            guard,
            changed,
            sync_files,
        } = self.start_reading(info_hash, index)?;
        drop(mutation);
        if changed {
            let _ = self.persist(info_hash).await;
        }
        if self.complete_file(info_hash, index) {
            let file = tokio::fs::File::open(self.finished_path(info_hash, &handle, index)?)
                .await
                .map_err(open_file_error)?;
            return Ok(OpenedFile {
                name,
                len,
                reader: Box::new(file),
                guard,
            });
        }
        if let Some(files) = sync_files {
            let _ = self.session.update_only_files(&handle, &files).await;
        }
        if crate::engine::is_paused(&handle) {
            let _ = self.session.unpause(&handle).await;
        }
        handle.wait_until_initialized().await.map_err(engine_error)?;
        let stream = handle.clone().stream(index).await.map_err(engine_error)?;
        Ok(OpenedFile {
            name,
            len,
            reader: Box::new(stream),
            guard,
        })
    }
}

fn open_file_error(error: std::io::Error) -> AppError {
    if error.kind() == std::io::ErrorKind::NotFound {
        AppError::not_found("Media file is missing from disk.")
    } else {
        AppError::internal(error)
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    #[test]
    fn maps_missing_backing_file_to_not_found() {
        let missing = open_file_error(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"));
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let denied = open_file_error(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"));
        assert_eq!(denied.status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
