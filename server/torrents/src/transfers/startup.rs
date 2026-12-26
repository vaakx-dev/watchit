use std::sync::Arc;

use watchit_core::AppResult;

use super::entry::Entry;
use super::{Transfers, store, valid_info_hash};
use crate::{engine, locations, queue};

impl Transfers {
    pub async fn restore(self: &Arc<Self>) -> AppResult<()> {
        let (saved, ranks, mut library) = self
            .db
            .run(|conn| Ok((store::load(conn)?, queue::load_ranks(conn)?, locations::load_library(conn)?)))
            .await?;
        let mut unresolved = Vec::new();
        for (record, files) in saved {
            let hash = valid_info_hash(&record.info_hash)?;
            let mut entry = Entry::new(record, files);
            if ranks.contains_key(&hash) {
                entry.saved = Some((entry.record.clone(), entry.files.clone()));
            }
            if matches!(&entry.record.trackers, engine::Trackers::Magnet(sources) if sources.is_empty())
                && crate::title_id::TitleId::parse(&entry.record.title_id).is_ok()
            {
                entry.record.trackers = engine::Trackers::Public(Vec::new());
            }
            entry.library = library.remove(&hash).unwrap_or_default();
            entry.queue_rank = ranks.get(&hash).copied().unwrap_or_else(|| queue::next_rank(&self.entries()));
            let retry = entry.record.error.is_none()
                || matches!(entry.record.trackers, engine::Trackers::Magnet(_) | engine::Trackers::Public(_));
            self.entries().insert(hash.clone(), entry);
            match engine::cached_metadata(&self.session, &self.session_folder, &hash).await {
                Ok(metadata) => {
                    if let Err(error) = self.complete_metadata(&hash, Ok(metadata)).await {
                        tracing::warn!(%hash, %error, "could not restore cached torrent");
                    }
                }
                Err(_) if retry => unresolved.push(hash),
                Err(_) => {}
            }
        }
        self.restore_replacements().await?;
        for hash in unresolved {
            self.fetch_metadata(&hash);
        }
        self.load_pending_deletions().await;
        self.refresh_engine().await;
        self.reconcile(self.load_watched_ids(self.settings().auto_remove_watched).await, super::now())
            .await;
        self.emit_changes();
        Ok(())
    }
}
