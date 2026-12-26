use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use watchit_catalog::{Catalog, CatalogKind, MediaKind};
use watchit_core::{AppError, AppResult, Region};

use super::types::{RankedItem, RankingTier, Rankings, UnratedTitles};
use crate::query::kind_condition;
use crate::rating::Rating;
use crate::shelves::build_items;
use crate::titles::{LIBRARY_TITLES, LibraryRow, RANKING_ORDER, RECENT_ORDER};

fn tier(conn: &Connection, profile: i64, media_kind: &str, rating: Rating, except: &str) -> AppResult<Vec<String>> {
    let sql = format!(
        "{LIBRARY_TITLES} SELECT id FROM lib WHERE kind = ?2 AND rating = ?3 AND id <> ?4 ORDER BY {RANKING_ORDER}"
    );
    let ids = conn
        .prepare_cached(&sql)?
        .query_map(params![profile, media_kind, rating, except], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn write(conn: &Connection, profile: i64, ids: &[String]) -> AppResult<()> {
    let mut statement = conn.prepare_cached("UPDATE library_entries SET position = ?3 WHERE profile_id = ?1 AND id = ?2")?;
    for (index, id) in ids.iter().enumerate() {
        statement.execute(params![profile, id, index as i64 + 1])?;
    }
    Ok(())
}

pub fn rating_changed(
    conn: &Connection,
    profile: i64,
    id: &str,
    kind: MediaKind,
    previous: Option<Rating>,
    rating: Option<Rating>,
) -> AppResult<()> {
    let Some(rating) = rating else {
        conn.prepare_cached("UPDATE library_entries SET position = NULL WHERE profile_id = ?1 AND id = ?2")?
            .execute(params![profile, id])?;
        return Ok(());
    };
    let media_kind = match kind {
        MediaKind::Movie => "movie",
        MediaKind::Series => "series",
        MediaKind::Episode => return Ok(()),
    };
    let mut ids = tier(conn, profile, media_kind, rating, id)?;
    if previous.is_some_and(|previous| rating < previous) {
        ids.insert(0, id.to_owned());
    } else {
        ids.push(id.to_owned());
    }
    write(conn, profile, &ids)
}

pub fn place(conn: &mut Connection, profile: i64, kind: CatalogKind, id: &str, before: Option<&str>) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(Option<Rating>, String)> = tx
        .prepare_cached(&format!(
            "{LIBRARY_TITLES} SELECT rating, kind FROM lib WHERE id = ?2 AND {}",
            kind_condition(kind)
        ))?
        .query_row(params![profile, id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let (Some(rating), media_kind) = row.unwrap_or((None, String::new())) else {
        return Err(AppError::bad_request("Only rated movies and series can be ranked."));
    };
    let mut ids = tier(&tx, profile, &media_kind, rating, id)?;
    let index = match before {
        None => ids.len(),
        Some(before) => ids
            .iter()
            .position(|other| other == before)
            .ok_or_else(|| AppError::bad_request("Titles can only be moved within their rating tier."))?,
    };
    ids.insert(index, id.to_owned());
    write(&tx, profile, &ids)?;
    tx.commit()?;
    Ok(())
}

pub fn rankings(conn: &Connection, catalog: &Catalog, profile: i64, kind: CatalogKind, region: Option<Region>) -> AppResult<Rankings> {
    let sql = format!(
        "{LIBRARY_TITLES} SELECT * FROM lib WHERE rating IS NOT NULL AND {} ORDER BY {RANKING_ORDER}",
        kind_condition(kind)
    );
    let rows: Vec<LibraryRow> = conn
        .prepare_cached(&sql)?
        .query_map([profile], LibraryRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    let (items, _) = build_items(conn, catalog, profile, &rows, region)?;
    let mut tiers: Vec<RankingTier> = Vec::new();
    for (index, (row, item)) in rows.iter().zip(items).enumerate() {
        let Some(rating) = row.rating else { continue };
        if tiers.last().is_none_or(|tier| tier.rating != rating) {
            tiers.push(RankingTier { rating, items: Vec::new() });
        }
        let tier = tiers.last_mut().expect("a tier was just pushed");
        let position = tier.items.len() + 1;
        tier.items.push(RankedItem {
            item,
            rank: index + 1,
            position,
        });
    }
    Ok(Rankings { kind, tiers })
}

pub fn unrated(conn: &Connection, catalog: &Catalog, profile: i64, kind: CatalogKind, region: Option<Region>) -> AppResult<UnratedTitles> {
    let sql = format!(
        "{LIBRARY_TITLES} SELECT id FROM lib WHERE status = 'watched' AND rating IS NULL AND {} ORDER BY {RECENT_ORDER}",
        kind_condition(kind)
    );
    let ids: Vec<String> = conn
        .prepare_cached(&sql)?
        .query_map([profile], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let (titles, _) = catalog.entries(conn, &ids, region)?;
    Ok(UnratedTitles { kind, titles })
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use rusqlite::Connection;
    use watchit_catalog::CatalogKind;

    use super::place;

    #[test]
    fn star_tier_reordering_isolates_movies_and_series() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE profiles (id INTEGER PRIMARY KEY);
             CREATE TABLE titles (id TEXT PRIMARY KEY, title TEXT NOT NULL, year INTEGER, kind TEXT NOT NULL, anime INTEGER NOT NULL DEFAULT 0);
             INSERT INTO profiles (id) VALUES (1);
             INSERT INTO titles (id, title, year, kind, anime) VALUES
               ('tt1', 'Alpha Movie', 2020, 'movie', 0),
               ('tt2', 'Beta Movie', 2021, 'movie', 0),
               ('tt3', 'Gamma Series', 2022, 'series', 0);",
        )
        .unwrap();
        conn.execute_batch(crate::entries::TABLE).unwrap();
        conn.execute_batch(crate::progress::TABLE).unwrap();
        conn.execute_batch(
            "INSERT INTO library_entries (profile_id, id, rating, position) VALUES
               (1, 'tt1', 5.0, 1),
               (1, 'tt2', 5.0, 2),
               (1, 'tt3', 5.0, 1);",
        )
        .unwrap();

        let cross_kind = place(&mut conn, 1, CatalogKind::Movie, "tt1", Some("tt3")).unwrap_err();
        assert_eq!(cross_kind.status, StatusCode::BAD_REQUEST);

        let cross_kind_all = place(&mut conn, 1, CatalogKind::All, "tt1", Some("tt3")).unwrap_err();
        assert_eq!(cross_kind_all.status, StatusCode::BAD_REQUEST);

        let wrong_tab = place(&mut conn, 1, CatalogKind::Series, "tt1", None).unwrap_err();
        assert_eq!(wrong_tab.status, StatusCode::BAD_REQUEST);

        place(&mut conn, 1, CatalogKind::Movie, "tt2", Some("tt1")).unwrap();
        let pos_tt2: i64 = conn
            .query_row("SELECT position FROM library_entries WHERE profile_id = 1 AND id = 'tt2'", [], |row| row.get(0))
            .unwrap();
        let pos_tt1: i64 = conn
            .query_row("SELECT position FROM library_entries WHERE profile_id = 1 AND id = 'tt1'", [], |row| row.get(0))
            .unwrap();
        let pos_tt3: i64 = conn
            .query_row("SELECT position FROM library_entries WHERE profile_id = 1 AND id = 'tt3'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(pos_tt2, 1);
        assert_eq!(pos_tt1, 2);
        assert_eq!(pos_tt3, 1);
    }
}
