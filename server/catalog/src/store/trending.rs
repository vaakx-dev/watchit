use std::collections::HashMap;

use rusqlite::types::Value;
use rusqlite::{Connection, params};
use watchit_artwork::{Artwork, ImageSet, backdrop_url};
use watchit_core::{AppResult, Region};

use crate::clock::{DAY_MS, day, now_ms};
use crate::model::{CatalogKind, TrendingEntry, TrendingPage};
use crate::regional;
use crate::store::browse::{excluded_condition, kind_condition, trending_column};
use crate::store::entry::{ENTRY_COLUMNS, ENTRY_WIDTH, EntryRow, PAGE_SIZE, images, offset};

const HISTORY_DAYS: i64 = 30;
const HERO_PICKS: usize = 5;

fn resolve_backdrop(background: Option<&str>, fallback: &str) -> String {
    background
        .and_then(|source| backdrop_url(source).ok())
        .unwrap_or_else(|| fallback.to_owned())
}

pub(crate) fn save(conn: &Connection, kind: CatalogKind, ids: &[String]) -> AppResult<()> {
    let column = trending_column(kind);
    let now = now_ms();
    let today = day(now);
    conn.execute(
        "DELETE FROM trending WHERE kind = ?1 AND (day = ?2 OR day < ?3)",
        params![kind.as_str(), today, day(now - HISTORY_DAYS * DAY_MS)],
    )?;
    conn.execute(
        &format!(
            "UPDATE titles SET {column} = NULL WHERE {column} IS NOT NULL AND {}",
            kind_condition(kind)
        ),
        [],
    )?;
    let mut history = conn.prepare_cached("INSERT INTO trending (kind, day, rank, id) VALUES (?1, ?2, ?3, ?4)")?;
    let mut rank = conn.prepare_cached(&format!("UPDATE titles SET {column} = ?1 WHERE id = ?2"))?;
    for (index, id) in ids.iter().enumerate() {
        let position = index as i64 + 1;
        history.execute(params![kind.as_str(), today, position, id])?;
        rank.execute(params![position, id])?;
    }
    Ok(())
}

pub(crate) struct TrendingRow {
    pub entry: EntryRow,
    pub rank: i64,
    pub hero: Option<(Option<String>, String)>,
}

fn load_hero_details(conn: &Connection, ids: &[&str]) -> AppResult<HashMap<String, (Option<String>, String)>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(ids).unwrap_or_default();
    let mut statement = conn.prepare_cached(
        "SELECT titles.id,
                json_extract(titles.detail, '$.background'),
                json_extract(titles.detail, '$.synopsis')
         FROM json_each(?1) AS wanted
         JOIN titles ON titles.id = wanted.value",
    )?;
    let rows = statement
        .query_map([list], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?.unwrap_or_default()),
            ))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(rows)
}

pub(crate) fn query_rows(
    conn: &Connection,
    kind: CatalogKind,
    page: u32,
    excluded: &[String],
    hero: bool,
) -> AppResult<(Vec<TrendingRow>, bool)> {
    let column = trending_column(kind);
    let mut parameters = Vec::new();
    let hidden = if excluded.is_empty() {
        "1"
    } else {
        excluded_condition(excluded, &mut parameters)
    };
    parameters.push(Value::Integer(PAGE_SIZE as i64 + 1));
    parameters.push(Value::Integer(offset(page)));
    let sql = format!(
        "SELECT {ENTRY_COLUMNS}, titles.{column}
         FROM titles WHERE titles.{column} IS NOT NULL AND {} AND {hidden}
         ORDER BY titles.{column}, titles.kind DESC, titles.id LIMIT ? OFFSET ?",
        kind_condition(kind)
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let mut rows: Vec<TrendingRow> = statement
        .query_map(rusqlite::params_from_iter(parameters), |row| {
            Ok(TrendingRow {
                entry: EntryRow::read(row)?,
                rank: row.get(ENTRY_WIDTH)?,
                hero: None,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let has_next = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    if hero && page == 1 && !rows.is_empty() {
        let hero_count = rows.len().min(HERO_PICKS);
        let ids: Vec<&str> = rows[..hero_count].iter().map(|row| row.entry.id.as_str()).collect();
        let mut details = load_hero_details(conn, &ids)?;
        for row in &mut rows[..hero_count] {
            row.hero = details.remove(&row.entry.id);
        }
    }
    Ok((rows, has_next))
}

pub(crate) fn into_entries(rows: Vec<TrendingRow>, images: &ImageSet) -> Vec<TrendingEntry> {
    rows.into_iter()
        .map(|row| {
            let entry = row.entry.entry(images);
            let (backdrop, synopsis) = match row.hero {
                Some((background, synopsis)) => (Some(resolve_backdrop(background.as_deref(), &entry.artwork)), Some(synopsis)),
                None => (None, None),
            };
            TrendingEntry {
                entry,
                rank: row.rank,
                backdrop,
                synopsis,
            }
        })
        .collect()
}

pub(crate) fn page(
    conn: &Connection,
    artwork: &Artwork,
    kind: CatalogKind,
    page: u32,
    excluded: &[String],
    hero: bool,
    region: Option<Region>,
) -> AppResult<TrendingPage> {
    let (mut rows, has_next) = query_rows(conn, kind, page, excluded, hero)?;
    if let Some(region) = region {
        let ids: Vec<String> = rows.iter().map(|row| row.entry.id.clone()).collect();
        let map = regional::lookup_batch(conn, &ids, Some(region))?;
        for row in &mut rows {
            if let Some(title) = map.get(&row.entry.id) {
                row.entry.title = title.clone();
            }
        }
    }
    let images = images(conn, artwork, rows.iter().map(|row| &row.entry))?;
    let kinds: &[&str] = if kind == CatalogKind::All {
        &["movie", "series"]
    } else {
        &[kind.as_str()]
    };
    let mut latest: Option<String> = None;
    for list in kinds {
        let day: Option<String> = conn
            .prepare_cached("SELECT MAX(day) FROM trending WHERE kind = ?1")?
            .query_row([list], |row| row.get(0))?;
        latest = latest.max(day);
    }
    Ok(TrendingPage {
        items: into_entries(rows, &images),
        page,
        has_next,
        day: latest,
        artwork_status: images.status,
    })
}
