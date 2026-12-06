pub mod add;
mod control;
mod engine_view;
mod entry;
pub mod evict;
mod events;
pub mod model;
pub mod pick;
pub mod prebuffer;
mod reader;
mod record;
pub mod routes;
mod schedule;
mod season;
pub mod snapshot;
mod startup;
pub mod storage;
mod store;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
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
pub use store::{create_tables, watched_ids};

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
    settings: RwLock<Settings>,
    entries: Mutex<HashMap<String, Entry>>,
    events: broadcast::Sender<TransferEvent>,
    pub resolved: Notify,
    pub importing: AtomicBool,
    pub prebuffers: prebuffer::Prebuffers,
    wake: Notify,
    pub followed_wake: Notify,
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
        Arc::new(Self {
            db,
            session,
            search,
            titles,
            bandwidth,
            session_folder,
            settings: RwLock::new(settings),
            entries: Mutex::default(),
            events: broadcast::channel(EVENT_BUFFER).0,
            resolved: Notify::new(),
            importing: AtomicBool::new(false),
            prebuffers: prebuffer::Prebuffers::default(),
            wake: Notify::new(),
            followed_wake: Notify::new(),
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().expect("settings lock").clone()
    }

    pub fn entries(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.entries.lock().expect("transfers lock")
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
        let saved = self
            .entries()
            .get(info_hash)
            .map(|entry| (entry.record.clone(), entry.files.clone(), entry.queue_rank));
        let Some((record, files, rank)) = saved else { return Ok(()) };
        self.db
            .run(move |conn| {
                store::save(conn, &record, &files)?;
                crate::queue::save_rank(conn, &record.info_hash, rank)
            })
            .await
    }

    pub async fn update_settings(self: &Arc<Self>, settings: Settings) -> AppResult<Settings> {
        let settings = settings.validated()?;
        let moved = settings.download_dir != self.settings().download_dir;
        let saved = settings.clone();
        self.db.run(move |conn| crate::settings::save(conn, &saved)).await?;
        *self.settings.write().expect("settings lock") = settings.clone();
        self.bandwidth.reschedule();
        if moved {
            let transfers = Arc::clone(self);
            tokio::spawn(async move { transfers.relocate_all().await });
        }
        self.wake();
        Ok(settings)
    }
}
