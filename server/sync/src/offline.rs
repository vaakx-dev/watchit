use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use futures::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;
use watchit_core::{AppError, AppResult};

use crate::media::{DownloadState, PcDownloadProgress, PcMediaItem, is_video};

pub fn valid_id(id: &str) -> bool {
    let Some((hash, index)) = id.split_once(':') else { return false };
    !hash.is_empty()
        && hash.len() <= 64
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        && index.bytes().all(|byte| byte.is_ascii_digit())
        && index.parse::<u32>().is_ok()
}

struct Entry {
    progress: PcDownloadProgress,
    cancel: Option<watch::Sender<()>>,
}

pub struct Copies {
    dir: PathBuf,
    entries: Mutex<BTreeMap<String, Entry>>,
    updates: watch::Sender<u64>,
}

fn remove(path: &Path) -> AppResult<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::internal(error)),
    }
}

fn complete(progress: &mut PcDownloadProgress, path: &Path) {
    progress.state = DownloadState::Completed;
    progress.local_path = Some(path.to_string_lossy().into_owned());
    progress.downloaded_bytes = progress.total_bytes;
    progress.progress = 1.0;
}

impl Copies {
    pub fn open(dir: PathBuf) -> AppResult<Self> {
        let copies = Self {
            dir,
            entries: Mutex::default(),
            updates: watch::channel(0).0,
        };
        for file in fs::read_dir(&copies.dir).map_err(AppError::internal)? {
            let path = file.map_err(AppError::internal)?.path();
            if !path.extension().is_some_and(|ext| ext == "json") {
                continue;
            }
            let bytes = fs::read(&path).map_err(AppError::internal)?;
            let Ok(mut progress) = serde_json::from_slice::<PcDownloadProgress>(&bytes) else {
                continue;
            };
            if !valid_id(&progress.id) || !is_video(&progress.file_name) {
                continue;
            }
            let target = copies.path(&progress.id);
            if path != target.with_extension("json") {
                continue;
            }
            remove(&target.with_extension("part"))?;
            if target.metadata().is_ok_and(|meta| meta.is_file() && meta.len() == progress.total_bytes) {
                complete(&mut progress, &target);
            } else {
                progress.state = DownloadState::Paused;
            }
            copies
                .entries
                .lock()
                .unwrap()
                .insert(progress.id.clone(), Entry { progress, cancel: None });
        }
        Ok(copies)
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(id.replace(':', "_")).with_extension("video")
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.updates.subscribe()
    }

    pub fn list(&self) -> Vec<PcDownloadProgress> {
        self.entries.lock().unwrap().values().map(|entry| entry.progress.clone()).collect()
    }

    pub fn saved(&self, id: &str) -> Option<(PathBuf, String)> {
        let entries = self.entries.lock().unwrap();
        let progress = &entries.get(id)?.progress;
        Some((PathBuf::from(progress.local_path.as_ref()?), progress.file_name.clone()))
    }

    pub fn delete(&self, id: &str) -> AppResult<()> {
        let mut entries = self.entries.lock().unwrap();
        let Some(entry) = entries.get(id) else { return Ok(()) };
        if entry.cancel.is_some() {
            return Err(AppError::bad_request("Copy in progress."));
        }
        let path = self.path(id);
        remove(&path)?;
        remove(&path.with_extension("json"))?;
        entries.remove(id);
        Ok(())
    }

    pub fn pause_all(&self) -> usize {
        let mut paused = 0;
        for entry in self.entries.lock().unwrap().values_mut() {
            if let Some(cancel) = &entry.cancel {
                let _ = cancel.send(());
                paused += 1;
            }
        }
        paused
    }

    pub fn start(&self, item: PcMediaItem) -> AppResult<(PcDownloadProgress, Option<watch::Receiver<()>>)> {
        if !valid_id(&item.id) || !item.ready || !is_video(&item.file_name) || item.size_bytes == 0 {
            return Err(AppError::bad_request("Video is not ready to copy."));
        }
        let mut entries = self.entries.lock().unwrap();
        if let Some(entry) = entries.get(&item.id)
            && (entry.cancel.is_some() || entry.progress.state == DownloadState::Completed)
        {
            return Ok((entry.progress.clone(), None));
        }
        let mut progress = PcDownloadProgress {
            id: item.id.clone(),
            media_id: item.id.clone(),
            title_id: item.title_id,
            file_name: item.file_name,
            state: DownloadState::Queued,
            stream_url: None,
            downloaded_bytes: 0,
            total_bytes: item.size_bytes,
            progress: 0.0,
            local_path: None,
            error: None,
        };
        let target = self.path(&item.id);
        let metadata = serde_json::to_vec(&progress).map_err(AppError::internal)?;
        fs::write(target.with_extension("tmp"), metadata).map_err(AppError::internal)?;
        fs::rename(target.with_extension("tmp"), target.with_extension("json")).map_err(AppError::internal)?;
        let old_name: String = progress
            .file_name
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let previous = self.dir.join(format!("{}_{old_name}", item.id.replace(':', "_")));
        if previous
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == progress.total_bytes)
        {
            fs::rename(previous, &target).map_err(AppError::internal)?;
            complete(&mut progress, &target);
            entries.insert(
                item.id,
                Entry {
                    progress: progress.clone(),
                    cancel: None,
                },
            );
            return Ok((progress, None));
        }
        let (sender, receiver) = watch::channel(());
        entries.insert(
            item.id,
            Entry {
                progress: progress.clone(),
                cancel: Some(sender),
            },
        );
        self.updates.send_modify(|rev| *rev = rev.wrapping_add(1));
        Ok((progress, Some(receiver)))
    }

    async fn transfer(&self, request: reqwest::RequestBuilder, id: &str, temp: &Path) -> Result<(), String> {
        let total = {
            let mut entries = self.entries.lock().unwrap();
            let entry = entries.get_mut(id).unwrap();
            entry.progress.state = DownloadState::Downloading;
            entry.progress.total_bytes
        };
        let response = request.send().await.map_err(|error| error.to_string())?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(format!("PC returned HTTP {}", response.status()));
        }
        if response.content_length().is_some_and(|len| len != total) {
            return Err("Video size changed.".into());
        }
        let mut file = tokio::fs::File::create(temp).await.map_err(|error| error.to_string())?;
        let mut stream = response.bytes_stream();
        let mut downloaded = 0u64;
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|error| error.to_string())?;
            downloaded += bytes.len() as u64;
            if downloaded > total {
                return Err("Video size changed.".into());
            }
            file.write_all(&bytes).await.map_err(|error| error.to_string())?;
            let mut entries = self.entries.lock().unwrap();
            let progress = &mut entries.get_mut(id).unwrap().progress;
            progress.downloaded_bytes = downloaded;
            progress.progress = downloaded as f64 / total as f64;
        }
        if downloaded != total {
            return Err("Incomplete video.".into());
        }
        file.flush().await.map_err(|error| error.to_string())?;
        file.sync_all().await.map_err(|error| error.to_string())
    }

    pub async fn run(&self, request: reqwest::RequestBuilder, id: String, mut cancel: watch::Receiver<()>) {
        let target = self.path(&id);
        let temp = target.with_extension("part");
        let result = tokio::select! {
            biased;
            _ = cancel.changed() => None,
            result = self.transfer(request, &id, &temp) => Some(result),
        };
        let mut entries = self.entries.lock().unwrap();
        let entry = entries.get_mut(&id).unwrap();
        entry.cancel = None;
        let progress = &mut entry.progress;
        let outcome = result.map(|result| result.and_then(|_| fs::rename(&temp, &target).map_err(|error| error.to_string())));
        match outcome {
            Some(Ok(())) => complete(progress, &target),
            Some(Err(error)) => {
                progress.state = DownloadState::Failed;
                progress.error = Some(error);
            }
            None => progress.state = DownloadState::Paused,
        }
        if progress.state != DownloadState::Completed {
            progress.downloaded_bytes = 0;
            progress.progress = 0.0;
            let _ = remove(&temp);
        }
        self.updates.send_modify(|rev| *rev = rev.wrapping_add(1));
    }
}
