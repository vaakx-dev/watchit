mod files;
mod records;

#[cfg(test)]
mod tests;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tokio::sync::{Notify, broadcast};
use watchit_artwork::{Artwork, Fetched, ImageKey};
use watchit_core::{AppError, AppResult, Context, Db};

use crate::clock::{iso, now_ms};
use crate::model::Title;
use crate::store::titles::{stored, view};
use files::{MAX_IMAGE_FILES, MAX_TITLE_FILES, ensure_dirs, housekeep, prune, read_json, write_json};
use records::{ImageRecord, local_images, title_record};

const MAX_PENDING_IDS: usize = 16_384;
const PRUNE_EVERY: usize = 256;

#[derive(Default)]
struct Pending {
    order: VecDeque<String>,
    seen: HashSet<String>,
}

impl Pending {
    fn push(&mut self, ids: Vec<String>) -> bool {
        let mut added = false;
        for id in ids {
            if self.seen.contains(&id) {
                continue;
            }
            if self.order.len() >= MAX_PENDING_IDS
                && let Some(dropped) = self.order.pop_front()
            {
                self.seen.remove(&dropped);
            }
            self.seen.insert(id.clone());
            self.order.push_back(id);
            added = true;
        }
        added
    }

    fn drain(&mut self) -> Vec<String> {
        self.seen.clear();
        self.order.drain(..).collect()
    }
}

#[derive(Clone)]
pub(crate) struct Attribution {
    pending: Arc<Mutex<Pending>>,
    wake: Arc<Notify>,
}

struct Archive {
    db: Db,
    folder: PathBuf,
    pending: Arc<Mutex<Pending>>,
    wake: Arc<Notify>,
}

impl Attribution {
    pub fn open(context: &Context, artwork: &Artwork) -> AppResult<Self> {
        let folder = context.paths.folder("attribution").map_err(AppError::internal)?;
        ensure_dirs(&folder).map_err(AppError::internal)?;
        let pending = Arc::new(Mutex::new(Pending::default()));
        let wake = Arc::new(Notify::new());
        let archive = Archive {
            db: context.db.clone(),
            folder,
            pending: pending.clone(),
            wake: wake.clone(),
        };
        let stopping = context.background.stopping();
        context.background.spawn(archive.run(artwork.subscribe(), stopping));
        Ok(Self { pending, wake })
    }

    pub fn enqueue(&self, ids: Vec<String>) {
        if self.pending.lock().unwrap().push(ids) {
            self.wake.notify_one();
        }
    }
}

impl Archive {
    async fn run(self, mut fetched: broadcast::Receiver<Fetched>, stopping: impl Future<Output = ()>) {
        let mut stopping = std::pin::pin!(stopping);
        let init_folder = self.folder.clone();
        tokio::select! {
            result = tokio::task::spawn_blocking(move || housekeep(&init_folder)) => {
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => tracing::warn!(%error, "attribution startup housekeeping failed"),
                    Err(error) => tracing::warn!(%error, "attribution startup housekeeping stopped"),
                }
            }
            () = &mut stopping => return,
        }
        let mut stop = false;
        let mut fetched_open = true;
        let mut writes = 0usize;
        while !stop {
            let mut images: Vec<Fetched> = Vec::new();
            let mut ids = self.pending.lock().unwrap().drain();
            if ids.is_empty() {
                tokio::select! {
                    () = self.wake.notified() => {
                        ids = self.pending.lock().unwrap().drain();
                    }
                    result = fetched.recv(), if fetched_open => match result {
                        Ok(event) => images.push(event),
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => fetched_open = false,
                    },
                    () = &mut stopping => stop = true,
                }
            }
            if fetched_open {
                loop {
                    match fetched.try_recv() {
                        Ok(event) => images.push(event),
                        Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                        Err(broadcast::error::TryRecvError::Closed) => {
                            fetched_open = false;
                            break;
                        }
                        Err(broadcast::error::TryRecvError::Empty) => break,
                    }
                }
            }
            if ids.is_empty() && images.is_empty() {
                continue;
            }
            writes += ids.len() + images.len();
            let should_prune = writes >= PRUNE_EVERY;
            if should_prune {
                writes = 0;
            }
            let (db, folder) = (self.db.clone(), self.folder.clone());
            let written = tokio::task::spawn_blocking(move || {
                write_batch(&db, &folder, &ids, &images, should_prune);
            })
            .await;
            if let Err(error) = written {
                tracing::warn!(%error, "attribution writer stopped");
            }
        }
    }
}

fn load_titles(db: &Db, ids: &[String]) -> AppResult<Vec<Title>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    db.run_blocking(|conn| {
        let mut loaded = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(stored) = stored(conn, id)? else { continue };
            let keys: Vec<ImageKey> = stored.poster.iter().cloned().collect();
            let images = Artwork::versions(conn, &keys)?;
            loaded.push(view(&stored, &images));
        }
        Ok(loaded)
    })
}

fn write_batch(db: &Db, folder: &Path, ids: &[String], images: &[Fetched], should_prune: bool) {
    match load_titles(db, ids) {
        Ok(titles) => {
            for title in &titles {
                if let Err(error) = record_title(folder, title) {
                    tracing::warn!(%error, id = %title.entry.id, "attribution title not written");
                }
            }
        }
        Err(error) => tracing::warn!(%error, "attribution titles not loaded"),
    }
    for event in images {
        if let Err(error) = record_fetch(folder, event) {
            tracing::warn!(%error, key = %event.key, "attribution fetch not written");
        }
    }
    if should_prune {
        if let Err(error) = prune(&folder.join("titles"), MAX_TITLE_FILES) {
            tracing::warn!(%error, "attribution titles not pruned");
        }
        if let Err(error) = prune(&folder.join("images"), MAX_IMAGE_FILES) {
            tracing::warn!(%error, "attribution images not pruned");
        }
    }
}

fn record_title(folder: &Path, title: &Title) -> AppResult<()> {
    let recorded_at = iso(now_ms());
    let images = local_images(title);
    for image in &images {
        let path = folder.join("images").join(format!("{}.json", image.key));
        let previous: Option<ImageRecord> = read_json(&path)?;
        let mut record = previous.clone().unwrap_or_else(|| ImageRecord {
            key: image.key.clone(),
            url: image.url.clone(),
            title_ids: Vec::new(),
            first_recorded_at: recorded_at.clone(),
            last_recorded_at: recorded_at.clone(),
            credits: Vec::new(),
        });
        if !record.title_ids.contains(&title.entry.id) {
            record.title_ids.push(title.entry.id.clone());
            record.title_ids.sort();
        }
        let same = |credit: &records::Credit| {
            records::Credit {
                retrieved_at: None,
                ..credit.clone()
            } == records::Credit {
                retrieved_at: None,
                ..image.credit.clone()
            }
        };
        match record.credits.iter_mut().find(|credit| same(credit)) {
            Some(credit) => credit.retrieved_at = image.credit.retrieved_at.clone().or(credit.retrieved_at.take()),
            None => record.credits.push(image.credit.clone()),
        }
        if previous.as_ref() != Some(&record) {
            record.last_recorded_at = recorded_at.clone();
            write_json(&path, &record)?;
        }
    }
    let name = utf8_percent_encode(&title.entry.id, NON_ALPHANUMERIC).to_string();
    let path = folder.join("titles").join(format!("{name}.json"));
    let snapshot = title_record(title, &images, &recorded_at);
    let current = serde_json::to_value(&snapshot).map_err(AppError::internal)?;
    let previous: Option<serde_json::Value> = read_json(&path)?;
    let unchanged = previous.is_some_and(|mut previous| {
        previous["recorded_at"] = current["recorded_at"].clone();
        previous == current
    });
    if !unchanged {
        write_json(&path, &snapshot)?;
    }
    Ok(())
}

fn record_fetch(folder: &std::path::Path, event: &Fetched) -> AppResult<()> {
    let path = folder.join("images").join(format!("{}.json", event.key));
    let Some(mut record) = read_json::<ImageRecord>(&path)? else {
        return Ok(());
    };
    let retrieved_at = iso(event.fetched_at);
    let mut changed = false;
    for credit in record.credits.iter_mut().filter(|credit| credit.source.is_some()) {
        if credit.retrieved_at.as_deref() != Some(retrieved_at.as_str()) {
            credit.retrieved_at = Some(retrieved_at.clone());
            changed = true;
        }
    }
    if changed {
        record.last_recorded_at = iso(now_ms());
        write_json(&path, &record)?;
    }
    Ok(())
}
