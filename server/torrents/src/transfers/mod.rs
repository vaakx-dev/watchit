pub mod add;
mod cleanup;
mod control;
mod engine_view;
mod entry;
pub mod evict;
mod events;
pub mod notification;
#[cfg(test)]
mod lifecycle;
pub mod model;
pub mod pick;
pub mod prebuffer;
mod reader;
mod record;
mod replacement;
pub mod routes;
mod schedule;
mod season;
pub mod snapshot;
mod startup;
pub mod storage;
mod store;
pub(crate) mod watched;

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, RwLock, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use librqbit::Session;
use tokio::sync::{Notify, broadcast};
use watchit_core::{AppResult, Db};

pub use add::valid_info_hash;
pub use entry::{Entry, Progress};
pub use events::TransferEvent;
pub use record::{Choice, Pick};
#[cfg(test)]
pub use record::{FileRecord, Record};
pub use season::SeasonRequest;
pub use store::create_tables;

use crate::bandwidth::Bandwidth;
use crate::search::Search;
use crate::settings::Settings;
use crate::titles::Titles;

const EVENT_BUFFER: usize = 256;

pub struct Transfers {
    pub db: Db,
    pub session: Arc<Session>,
    pub search: Search,
    pub titles: Arc<dyn Titles>,
    pub bandwidth: Bandwidth,
    pub session_folder: PathBuf,
    pub(crate) discovery: crate::engine::Discovery,
    settings: RwLock<Settings>,
    entries: Mutex<HashMap<String, Entry>>,
    mutations: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    events: broadcast::Sender<TransferEvent>,
    pub resolved: Notify,
    pub importing: AtomicBool,
    pub prebuffers: prebuffer::Prebuffers,
    wake: Notify,
    pub followed_wake: Notify,
    pub(crate) follow_edit: tokio::sync::Mutex<()>,
    pub(crate) follow_changes: tokio::sync::watch::Sender<()>,
    persistence: Arc<tokio::sync::Mutex<()>>,
    pending_deletions: Mutex<BTreeSet<cleanup::PendingDeletion>>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs() as i64)
}

impl Transfers {
    pub fn new(
        db: Db,
        session: Arc<Session>,
        search: Search,
        titles: Arc<dyn Titles>,
        session_folder: PathBuf,
        settings: Settings,
        bandwidth: Bandwidth,
    ) -> Arc<Self> {
        let discovery = crate::engine::Discovery::for_session(&session);
        Self::new_with_discovery(db, session, search, titles, session_folder, settings, bandwidth, discovery)
    }

    pub fn new_with_discovery(
        db: Db,
        session: Arc<Session>,
        search: Search,
        titles: Arc<dyn Titles>,
        session_folder: PathBuf,
        settings: Settings,
        bandwidth: Bandwidth,
        discovery: crate::engine::Discovery,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            search,
            titles,
            bandwidth,
            session_folder,
            discovery,
            settings: RwLock::new(settings),
            entries: Mutex::default(),
            mutations: Mutex::default(),
            events: broadcast::channel(EVENT_BUFFER).0,
            resolved: Notify::new(),
            importing: AtomicBool::new(false),
            prebuffers: prebuffer::Prebuffers::default(),
            wake: Notify::new(),
            followed_wake: Notify::new(),
            follow_edit: tokio::sync::Mutex::default(),
            follow_changes: tokio::sync::watch::channel(()).0,
            persistence: Arc::default(),
            pending_deletions: Mutex::default(),
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().expect("settings lock").clone()
    }

    pub fn entries(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.entries.lock().expect("transfers lock")
    }

    pub(crate) async fn mutation(&self, hash: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.mutations.lock().expect("transfer mutation locks");
            locks.retain(|_, lock| lock.strong_count() > 0);
            locks.get(hash).and_then(Weak::upgrade).unwrap_or_else(|| {
                let lock = Arc::new(tokio::sync::Mutex::new(()));
                locks.insert(hash.to_owned(), Arc::downgrade(&lock));
                lock
            })
        };
        lock.lock_owned().await
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.events.subscribe()
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn notify_followed(&self) {
        self.followed_wake.notify_one();
    }

    pub async fn persist(&self, info_hash: &str) -> AppResult<()> {
        let guard = self.persistence.clone().lock_owned().await;
        let pending = {
            let entries = self.entries();
            let Some(entry) = entries.get(info_hash).filter(|entry| entry.needs_save()) else {
                return Ok(());
            };
            entry.pending_save()
        };
        let (_guard, saved) = self
            .db
            .run(move |conn| {
                store::save(conn, &pending.record, pending.files.as_deref(), pending.rank)?;
                Ok((guard, pending))
            })
            .await?;
        if let Some(entry) = self.entries().get_mut(info_hash) {
            entry.mark_saved(saved.record, saved.files);
        }
        Ok(())
    }

    pub async fn change_settings(
        self: &Arc<Self>,
        prepare: impl FnOnce(&Settings) -> AppResult<Settings> + Send + 'static,
        restore: impl FnOnce(&rusqlite::Transaction<'_>) -> AppResult<()> + Send + 'static,
    ) -> AppResult<Settings> {
        let transfers = Arc::clone(self);
        self.db
            .run(move |conn| {
                let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                let current = transfers.settings();
                let settings = prepare(&current)?.validated()?;
                crate::settings::save(&tx, &settings)?;
                restore(&tx)?;
                let mut live = transfers.settings.write().expect("settings lock");
                tx.commit()?;
                *live = settings.clone();
                drop(live);
                transfers.bandwidth.reschedule();
                transfers.wake();
                if current.download_dir != settings.download_dir {
                    tokio::spawn(async move { transfers.relocate_all().await });
                }
                Ok(settings)
            })
            .await
    }
}
