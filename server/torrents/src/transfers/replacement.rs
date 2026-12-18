#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use librqbit::TorrentStatsState;
use watchit_core::{AppError, AppResult};

use super::model::{Kind, Transfer};
use super::record::FileRecord;
use super::{Entry, Transfers, valid_info_hash};
use crate::release::files;
use crate::title_id::TitleId;

pub(super) struct Original {
    hash: String,
    identity: Arc<()>,
}

fn covers<'a>(original: &[FileRecord], replacements: impl Iterator<Item = &'a FileRecord>) -> bool {
    let available: HashSet<_> = replacements
        .filter(|file| file.size_bytes > 0 && files::is_feature(&file.name))
        .filter_map(|file| file.title_id.as_deref())
        .collect();
    let mut videos = original.iter().filter(|file| files::is_feature(&file.name)).peekable();
    videos.peek().is_some() && videos.all(|file| file.title_id.as_deref().is_some_and(|id| available.contains(id)))
}

fn confirmed(entry: &Entry) -> bool {
    let progress = entry.progress();
    entry.record.kind == Kind::Download
        && entry.relocation.is_none()
        && entry.record.error.is_none()
        && entry.file_error.is_none()
        && entry.record.picks.is_empty()
        && matches!(progress.engine_state(), Some(TorrentStatsState::Paused | TorrentStatsState::Live))
        && progress.finished()
}

fn ready(entries: &HashMap<String, Entry>, hash: &str, targets: &BTreeSet<String>) -> bool {
    let Some(original) = entries.get(hash) else { return false };
    if original.replacements != *targets
        || original.record.pinned
        || original.replacement_request.strong_count() > 0
        || original.has_leases()
        || original.readers > 0
        || original.relocation.is_some()
        || original.handle.is_none()
        || !original.record.picks.is_empty()
        || targets.is_empty()
    {
        return false;
    }
    if !targets.iter().all(|id| entries.get(id).is_some_and(confirmed)) {
        return false;
    }
    covers(&original.files, targets.iter().flat_map(|id| &entries[id].files))
}

impl Transfers {
    pub(super) fn replacement_origin(&self, replaces: Option<&str>, title: &str) -> AppResult<Option<Original>> {
        let Some(id) = replaces else { return Ok(None) };
        let hash = valid_info_hash(id)?;
        let mut entries = self.entries();
        let entry = entries
            .get_mut(&hash)
            .ok_or_else(|| AppError::not_found("The original download was removed."))?;
        let current = TitleId::parse(&entry.record.title_id)?;
        if entry.record.kind != Kind::Download
            || !(current.series() == Some(title)
                || entry.record.title_id == title
                || entry.files.iter().any(|file| file.title_id.as_deref() == Some(title)))
        {
            return Err(AppError::bad_request("Choose a source for the same title."));
        }
        if entry.record.pinned || entry.files.is_empty() {
            return Ok(None);
        }
        if entry.replacement_request.strong_count() > 0 {
            return Err(AppError::bad_request("Another replacement is being selected."));
        }
        let identity = Arc::new(());
        entry.replacement_request = Arc::downgrade(&identity);
        Ok(Some(Original { hash, identity }))
    }

    async fn lock_replacement(&self, original: &str, targets: &BTreeSet<String>) -> Vec<tokio::sync::OwnedMutexGuard<()>> {
        let mut guards = Vec::new();
        for id in targets.iter().map(String::as_str).chain([original]).collect::<BTreeSet<_>>() {
            guards.push(self.mutation(id).await);
        }
        guards
    }

    pub(super) async fn register_replacement(&self, original: Option<Original>, added: &[Transfer]) -> AppResult<()> {
        let Some(Original { hash, identity }) = original else { return Ok(()) };
        let targets: BTreeSet<_> = added.iter().map(|transfer| transfer.id.clone()).collect();
        if targets.is_empty() || targets.contains(&hash) {
            return Err(AppError::bad_request("Choose a different source."));
        }
        let _guards = self.lock_replacement(&hash, &targets).await;
        {
            let entries = self.entries();
            if !entries
                .get(&hash)
                .is_some_and(|entry| entry.replacement_request.ptr_eq(&Arc::downgrade(&identity)))
            {
                return Err(AppError::not_found("The original download was removed."));
            }
            if entries.values().any(|entry| entry.replacements.contains(&hash))
                || !targets.iter().all(|id| {
                    entries
                        .get(id)
                        .is_some_and(|entry| entry.record.kind == Kind::Download && entry.replacements.is_empty())
                })
            {
                return Err(AppError::bad_request("This download is already replacing another source."));
            }
        }
        let (hash, targets) = self
            .db
            .run(move |conn| {
                let tx = conn.unchecked_transaction()?;
                tx.execute("DELETE FROM transfer_replacements WHERE original = ?1", [&hash])?;
                for target in &targets {
                    tx.execute(
                        "INSERT INTO transfer_replacements (original, replacement) VALUES (?1, ?2)",
                        [&hash, target],
                    )?;
                }
                tx.commit()?;
                Ok((hash, targets))
            })
            .await?;
        if let Some(entry) = self.entries().get_mut(&hash) {
            entry.replacements = targets;
        }
        self.wake();
        Ok(())
    }

    pub(super) async fn restore_replacements(&self) -> AppResult<()> {
        let pairs = self
            .db
            .run(|conn| {
                let mut statement = conn.prepare("SELECT original, replacement FROM transfer_replacements")?;
                Ok(statement
                    .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?)
            })
            .await?;
        let mut entries = self.entries();
        for (hash, target) in pairs {
            if let Some(entry) = entries.get_mut(&hash) {
                entry.replacements.insert(target);
            }
        }
        Ok(())
    }

    async fn readable_replacements(&self, hash: &str, targets: &BTreeSet<String>) -> bool {
        let files = {
            let entries = self.entries();
            let Some(original) = entries.get(hash).and_then(|entry| entry.handle.as_ref()) else {
                return false;
            };
            let mut files = Vec::new();
            for id in targets {
                let Some(entry) = entries.get(id) else { return false };
                let Some(handle) = entry.handle.as_ref() else { return false };
                if handle.output_folder() == original.output_folder() {
                    return false;
                }
                for file in &entry.files {
                    let Ok(path) = self.disk_path(handle, file.index) else { return false };
                    files.push((path, file.size_bytes));
                }
            }
            files
        };
        tokio::task::spawn_blocking(move || {
            files.into_iter().all(|(path, size)| {
                std::fs::File::open(path)
                    .and_then(|file| file.metadata())
                    .is_ok_and(|metadata| metadata.is_file() && metadata.len() == size)
            })
        })
        .await
        .unwrap_or(false)
    }

    pub(super) async fn finish_replacements(&self) {
        let pending: Vec<_> = {
            let entries = self.entries();
            entries
                .iter()
                .filter(|(hash, entry)| !entry.replacements.is_empty() && ready(&entries, hash, &entry.replacements))
                .map(|(hash, entry)| (hash.clone(), entry.replacements.clone()))
                .collect()
        };
        for (hash, targets) in pending {
            let _guards = self.lock_replacement(&hash, &targets).await;
            if self.prebuffers.contains_hash(&hash) || !self.readable_replacements(&hash, &targets).await {
                continue;
            }
            if let Err(error) = self.remove_locked(&hash, true, |entries| Ok(ready(entries, &hash, &targets))).await {
                tracing::warn!(%error, "could not retire original download");
            }
        }
    }
}
