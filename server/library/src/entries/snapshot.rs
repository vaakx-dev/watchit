use rusqlite::{Connection, params};
use watchit_catalog::MediaKind;
use watchit_core::{AppResult, Region};

use super::store;
use super::types::LibrarySnapshot;
use crate::Library;
use crate::seasons;

const RECENT_LIMIT: i64 = 24;
const IMPORT_BATCH: usize = 200;

fn ids(conn: &Connection, profile: i64, condition: &str, order: &str, limit: i64) -> AppResult<Vec<String>> {
    let sql = format!(
        "SELECT e.id FROM library_entries e JOIN titles ON titles.id = e.id WHERE e.profile_id = ?1 AND {condition} ORDER BY {order} LIMIT ?2"
    );
    let ids = conn
        .prepare_cached(&sql)?
        .query_map(params![profile, limit], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

impl Library {
    pub(crate) fn snapshot_from(&self, conn: &Connection, profile: i64, region: Option<Region>) -> AppResult<LibrarySnapshot> {
        let saved = ids(conn, profile, "e.saved = 1", "titles.title COLLATE NOCASE, titles.id", -1)?;
        let recent = ids(conn, profile, "e.opened_at IS NOT NULL", "e.opened_at DESC, titles.id", RECENT_LIMIT)?;
        let (saved, _) = self.catalog.entries(conn, &saved, region)?;
        let (recent, artwork_status) = self.catalog.entries(conn, &recent, region)?;
        Ok(LibrarySnapshot {
            entries: store::all(conn, profile)?,
            seasons: seasons::all(conn, profile)?,
            saved,
            recent,
            artwork_status,
        })
    }

    pub(crate) async fn snapshot(&self, profile: i64, region: Option<Region>) -> AppResult<LibrarySnapshot> {
        let library = self.clone();
        self.db.run(move |conn| library.snapshot_from(conn, profile, region)).await
    }

    pub(crate) fn request_missing(&self, conn: &Connection, profile: i64) -> AppResult<()> {
        let mut statement = conn.prepare_cached(
            "SELECT target.id, target.has_episodes
             FROM (
               SELECT COALESCE(series_id, id) AS id, MAX(series_id IS NOT NULL) AS has_episodes
               FROM library_entries WHERE profile_id = ?1 GROUP BY 1
             ) AS target
             LEFT JOIN titles ON titles.id = target.id
             WHERE titles.id IS NULL
             LIMIT ?2",
        )?;
        let missing: Vec<(String, bool)> = statement
            .query_map(params![profile, IMPORT_BATCH as i64], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, has_episodes) in missing {
            self.catalog
                .backfill_title(conn, &id, has_episodes.then_some(MediaKind::Series))?;
        }
        Ok(())
    }
}
