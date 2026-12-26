pub(crate) mod resolve;
mod wikidata;

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::Notify;
use watchit_core::{AppResult, Background, Db, Region};

use crate::clock::{DAY_MS, HOUR_MS, now_ms};
use crate::ids::is_imdb_id;
use crate::regional::resolve::{RegionalFact, alternate_search_titles, resolve_all};
use crate::regional::wikidata::fetch_batch;
use crate::store::browse::Facets;
use crate::store::entry::EntryRow;
use crate::store::search::build_search_text;

const FOUND_MS: i64 = 30 * DAY_MS;
const MISSING_MS: i64 = 7 * DAY_MS;
const FAILED_MS: i64 = HOUR_MS;
const GAP: Duration = Duration::from_millis(500);
const BATCH_SIZE: usize = 40;
const MAX_QUEUED: usize = 1024;

#[derive(Default)]
struct Pending {
    priority: VecDeque<String>,
    normal: VecDeque<String>,
    queued: HashSet<String>,
    in_flight: HashSet<String>,
}

impl Pending {
    fn push(&mut self, id: String, high: bool) -> bool {
        if self.in_flight.contains(&id) {
            return false;
        }
        if self.queued.contains(&id) {
            if high && !self.priority.iter().any(|existing| existing == &id) {
                self.normal.retain(|existing| existing != &id);
                self.priority.push_back(id);
            }
            return false;
        }
        if self.queued.len() >= MAX_QUEUED {
            if let Some(dropped) = self.normal.pop_front().or_else(|| self.priority.pop_front()) {
                self.queued.remove(&dropped);
            }
        }
        self.queued.insert(id.clone());
        if high {
            self.priority.push_back(id);
        } else {
            self.normal.push_back(id);
        }
        true
    }

    fn take_batch(&mut self) -> Vec<String> {
        let mut batch = Vec::with_capacity(BATCH_SIZE);
        while batch.len() < BATCH_SIZE {
            let next = self.priority.pop_front().or_else(|| self.normal.pop_front());
            let Some(id) = next else {
                break;
            };
            self.queued.remove(&id);
            self.in_flight.insert(id.clone());
            batch.push(id);
        }
        batch
    }

    fn finish_batch(&mut self, batch: &[String]) {
        for id in batch {
            self.in_flight.remove(id);
        }
    }

    fn has_work(&self) -> bool {
        !self.queued.is_empty() || !self.in_flight.is_empty()
    }
}

#[derive(Clone)]
pub(crate) struct RegionalTitles {
    inner: Arc<Inner>,
}

struct Inner {
    db: Db,
    facets: Arc<Facets>,
    enabled: bool,
    queue: Mutex<Pending>,
    wake: Notify,
}

fn sync_fresh(conn: &Connection, id: &str, now: i64) -> AppResult<Option<bool>> {
    let row = conn
        .prepare_cached("SELECT failed, updated_at FROM regional_title_sync WHERE title_id = ?1")?
        .query_row([id], |row| Ok((row.get::<_, bool>(0)?, row.get::<_, i64>(1)?)))
        .optional()?;
    let Some((failed, updated_at)) = row else {
        return Ok(None);
    };
    let has_rows: bool = conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM regional_titles WHERE title_id = ?1)")?
        .query_row([id], |row| row.get(0))?;
    let lifetime = if failed {
        FAILED_MS
    } else if has_rows {
        FOUND_MS
    } else {
        MISSING_MS
    };
    Ok(Some(now - updated_at < lifetime))
}

pub(crate) fn lookup_one(conn: &Connection, id: &str, region: Option<Region>) -> AppResult<Option<String>> {
    let Some(region) = region else {
        return Ok(None);
    };
    let title = conn
        .prepare_cached("SELECT title FROM regional_titles WHERE title_id = ?1 AND region = ?2")?
        .query_row(params![id, region.as_str()], |row| row.get::<_, String>(0))
        .optional()?;
    Ok(title)
}

pub(crate) fn lookup_batch(conn: &Connection, ids: &[String], region: Option<Region>) -> AppResult<HashMap<String, String>> {
    let Some(region) = region else {
        return Ok(HashMap::new());
    };
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(ids).unwrap_or_default();
    let mut statement = conn.prepare_cached(
        "SELECT title_id, title FROM regional_titles
         WHERE region = ?1 AND title_id IN (SELECT value FROM json_each(?2))",
    )?;
    let rows = statement
        .query_map(params![region.as_str(), list], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(rows)
}

pub(crate) fn apply_rows(conn: &Connection, rows: &mut [EntryRow], region: Option<Region>) -> AppResult<()> {
    let Some(region) = region else {
        return Ok(());
    };
    let ids: Vec<String> = rows
        .iter()
        .filter(|row| row.kind != crate::model::MediaKind::Episode)
        .map(|row| row.id.clone())
        .collect();
    let map = lookup_batch(conn, &ids, Some(region))?;
    if map.is_empty() {
        return Ok(());
    }
    for row in rows {
        if let Some(regional) = map.get(&row.id) {
            row.title = regional.clone();
        }
    }
    Ok(())
}

pub(crate) fn search_text_for_stored(conn: &Connection, id: &str, default_title: &str) -> AppResult<String> {
    let mut statement = conn.prepare_cached("SELECT DISTINCT title FROM regional_titles WHERE title_id = ?1")?;
    let alternates: Vec<String> = statement
        .query_map([id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(build_search_text(default_title, &alternates))
}

pub(crate) fn save_for_title(conn: &Connection, id: &str, facts: &[RegionalFact], failed: bool) -> AppResult<bool> {
    let now = now_ms();
    let default_title: Option<String> = conn
        .prepare_cached("SELECT title FROM titles WHERE id = ?1 AND kind <> 'episode'")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let Some(default_title) = default_title else {
        return Ok(false);
    };
    let mut search_changed = false;
    if !failed {
        let resolved = resolve_all(&default_title, facts);
        let alternates = alternate_search_titles(&default_title, &resolved, facts);
        conn.prepare_cached("DELETE FROM regional_titles WHERE title_id = ?1")?
            .execute([id])?;
        let mut insert = conn.prepare_cached(
            "INSERT INTO regional_titles (title_id, region, title) VALUES (?1, ?2, ?3)",
        )?;
        for (region, title) in &resolved {
            insert.execute(params![id, region.as_str(), title])?;
        }
        let search = build_search_text(&default_title, &alternates);
        search_changed = conn
            .prepare_cached("UPDATE titles SET search = ?2 WHERE id = ?1 AND search <> ?2")?
            .execute(params![id, search])?
            > 0;
    }
    conn.prepare_cached(
        "INSERT INTO regional_title_sync (title_id, failed, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(title_id) DO UPDATE SET failed = excluded.failed, updated_at = excluded.updated_at",
    )?
    .execute(params![id, failed, now])?;
    Ok(search_changed)
}

impl RegionalTitles {
    pub fn new(db: Db, facets: Arc<Facets>, enabled: bool) -> Self {
        Self {
            inner: Arc::new(Inner {
                db,
                facets,
                enabled,
                queue: Mutex::new(Pending::default()),
                wake: Notify::new(),
            }),
        }
    }

    pub fn start(&self, background: &Background) {
        if self.inner.enabled {
            background.spawn(self.inner.clone().run(background.stopping()));
        }
    }

    pub fn enqueue(&self, ids: impl IntoIterator<Item = String>, high: bool) {
        if !self.inner.enabled {
            return;
        }
        let mut woke = false;
        {
            let mut queue = self.inner.queue.lock().unwrap();
            for id in ids {
                if is_imdb_id(&id) && queue.push(id, high) {
                    woke = true;
                }
            }
        }
        if woke {
            self.inner.wake.notify_one();
        }
    }

    pub fn ensure(&self, conn: &Connection, ids: &[String], high: bool) -> AppResult<bool> {
        if !self.inner.enabled || ids.is_empty() {
            return Ok(false);
        }
        let now = now_ms();
        let mut pending = false;
        let mut to_queue = Vec::new();
        for id in ids {
            if !is_imdb_id(id) {
                continue;
            }
            match sync_fresh(conn, id, now)? {
                None => {
                    pending = true;
                    to_queue.push(id.clone());
                }
                Some(false) => {
                    to_queue.push(id.clone());
                }
                Some(true) => {}
            }
        }
        if !to_queue.is_empty() {
            self.enqueue(to_queue, high);
        }
        Ok(pending)
    }

    pub fn has_pending(&self) -> bool {
        self.inner.enabled && self.inner.queue.lock().unwrap().has_work()
    }
}

impl Inner {
    async fn run(self: Arc<Self>, stopping: impl Future<Output = ()>) {
        let client = reqwest::Client::new();
        let mut stopping = std::pin::pin!(stopping);
        loop {
            let batch = self.queue.lock().unwrap().take_batch();
            if batch.is_empty() {
                tokio::select! {
                    () = self.wake.notified() => continue,
                    () = &mut stopping => return,
                }
            }
            let fetched = tokio::select! {
                fetched = fetch_batch(&client, &batch) => fetched,
                () = &mut stopping => {
                    self.queue.lock().unwrap().finish_batch(&batch);
                    return;
                }
            };
            let ids = batch.clone();
            let saved = self
                .db
                .run(move |conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let mut search_changed = false;
                    match fetched {
                        Ok(grouped) => {
                            for id in &ids {
                                let facts = grouped.get(id).map(Vec::as_slice).unwrap_or(&[]);
                                if save_for_title(&tx, id, facts, false)? {
                                    search_changed = true;
                                }
                            }
                        }
                        Err(_) => {
                            for id in &ids {
                                save_for_title(&tx, id, &[], true)?;
                            }
                        }
                    }
                    tx.commit()?;
                    Ok(search_changed)
                })
                .await;
            match saved {
                Ok(true) => self.facets.clear(),
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "regional titles not saved"),
            }
            self.queue.lock().unwrap().finish_batch(&batch);
            tokio::select! {
                () = tokio::time::sleep(GAP) => {}
                () = &mut stopping => return,
            }
        }
    }
}
