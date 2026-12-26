use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use watchit_artwork::{Artwork, ImageKey};
use watchit_core::{AppError, AppResult};

use crate::clock::now_ms;
use crate::genres::{ALIAS_IDS, CANONICAL_LABELS, Genre, normalize};
use crate::model::{MediaKind, SeriesRef};
use crate::store::search::build_search_text;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Detail {
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<i64>,
    pub minutes: Option<i64>,
    pub synopsis: String,
    pub director: String,
    pub cast: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub trailers: Vec<String>,
    pub source_url: String,
    pub series: Option<SeriesRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Record {
    pub id: String,
    pub kind: MediaKind,
    pub title: String,
    pub year: Option<i64>,
    pub genres: Vec<Genre>,
    pub anime: bool,
    pub imdb_rating: Option<f64>,
    pub popularity: Option<f64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub detail: Detail,
}

impl Record {
    pub fn new(id: &str, kind: MediaKind) -> Self {
        Self {
            id: id.to_owned(),
            kind,
            title: String::new(),
            year: None,
            genres: Vec::new(),
            anime: false,
            imdb_rating: None,
            popularity: None,
            season: None,
            episode: None,
            detail: Detail::default(),
        }
    }

    pub fn series_id(&self) -> Option<&str> {
        self.detail.series.as_ref().map(|series| series.id.as_str())
    }

    pub fn poster_key(&self) -> Option<ImageKey> {
        self.detail
            .poster
            .as_deref()
            .and_then(|url| ImageKey::for_source(url).ok())
            .map(|(key, _)| key)
    }

    pub fn genre_labels(&self) -> Vec<String> {
        self.genres.iter().map(|genre| genre.label.clone()).collect()
    }
}

const RECORD_COLUMNS: &str = "kind, title, year, anime, imdb_rating, popularity, season, episode, detail, genres, updated_at, verified_at";

pub(crate) fn clear_details(conn: &mut Connection) -> AppResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE titles SET updated_at = 0, verified_at = NULL,
            detail = json_set(?1, '$.series', json_extract(detail, '$.series'), '$.poster', json_extract(detail, '$.poster'),
                '$.imdb_id', json_extract(detail, '$.imdb_id'), '$.tmdb_id', json_extract(detail, '$.tmdb_id'),
                '$.source_url', COALESCE(json_extract(detail, '$.source_url'), ''))
         WHERE updated_at > 0 OR verified_at IS NOT NULL",
        [serde_json::to_string(&Detail::default()).map_err(AppError::internal)?],
    )?;
    let rows: Vec<(String, String)> = {
        let mut select = tx.prepare(
            "SELECT id, title FROM titles
             WHERE kind <> 'episode'
               AND (id IN (SELECT title_id FROM regional_titles)
                 OR id IN (SELECT title_id FROM regional_title_sync)
                 OR instr(search, char(10)) > 0)",
        )?;
        let mapped = select.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        mapped.collect::<rusqlite::Result<_>>()?
    };
    {
        let mut update = tx.prepare("UPDATE titles SET search = ?2 WHERE id = ?1 AND search <> ?2")?;
        for (id, title) in rows {
            let search = build_search_text(&title, &[]);
            update.execute(params![id, search])?;
        }
    }
    tx.execute("DELETE FROM franchises", [])?;
    tx.execute("DELETE FROM regional_titles", [])?;
    tx.execute("DELETE FROM regional_title_sync", [])?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn load_meta(conn: &Connection, id: &str) -> AppResult<Option<(Record, i64, Option<i64>)>> {
    let sql = format!("SELECT {RECORD_COLUMNS} FROM titles WHERE id = ?1");
    let row = conn
        .prepare_cached(&sql)?
        .query_row([id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<f64>>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, Option<i64>>(6)?,
                row.get::<_, Option<i64>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, Option<i64>>(11)?,
            ))
        })
        .optional()?;
    let Some((kind, title, year, anime, imdb_rating, popularity, season, episode, detail, genres, updated_at, verified_at)) = row else {
        return Ok(None);
    };
    let labels: Vec<String> = serde_json::from_str(&genres).map_err(AppError::internal)?;
    let genres = normalize(labels.iter().map(String::as_str));
    let record = Record {
        id: id.to_owned(),
        kind: MediaKind::parse(&kind).ok_or_else(|| AppError::internal("unknown title kind"))?,
        title,
        year,
        genres,
        anime,
        imdb_rating,
        popularity,
        season,
        episode,
        detail: serde_json::from_str(&detail).map_err(AppError::internal)?,
    };
    Ok(Some((record, updated_at, verified_at)))
}

pub(crate) fn load(conn: &Connection, id: &str) -> AppResult<Option<Record>> {
    Ok(load_meta(conn, id)?.map(|(record, _, _)| record))
}

pub(crate) fn is_fresh(verified_at: Option<i64>, metadata_ms: i64) -> bool {
    verified_at.is_some_and(|at| (0..metadata_ms).contains(&(now_ms() - at)))
}

pub(crate) fn save(conn: &Connection, records: &[Record], verified_at: Option<i64>) -> AppResult<Vec<String>> {
    let now = now_ms();
    let mut changed = Vec::new();
    let mut images = Vec::new();
    for record in records {
        if let Some(source) = record.detail.poster.as_deref().and_then(|url| ImageKey::for_source(url).ok()) {
            images.push(source);
        }
        if load(conn, &record.id)?.as_ref() == Some(record) {
            conn.prepare_cached("UPDATE titles SET updated_at = ?2, verified_at = COALESCE(?3, verified_at) WHERE id = ?1")?
                .execute(params![record.id, now, verified_at])?;
            continue;
        }
        write(conn, record, now, verified_at)?;
        changed.push(record.id.clone());
    }
    Artwork::register(conn, &images)?;
    Ok(changed)
}

fn write(conn: &Connection, record: &Record, now: i64, verified_at: Option<i64>) -> AppResult<()> {
    let normalized = normalize(record.genres.iter().map(|genre| genre.label.as_str()));
    let genre_labels: Vec<&str> = normalized.iter().map(|genre| genre.label.as_str()).collect();
    let genres = serde_json::to_string(&genre_labels).map_err(AppError::internal)?;
    let detail = serde_json::to_string(&record.detail).map_err(AppError::internal)?;
    let poster = record.poster_key().map(|key| key.as_str().to_owned());
    let search = if record.kind == MediaKind::Episode {
        crate::store::search::normalize_search(&record.title)
    } else {
        crate::regional::search_text_for_stored(conn, &record.id, &record.title)?
    };
    conn.prepare_cached(
        "INSERT INTO titles (id, kind, title, search, year, poster, genres, anime, imdb_rating, popularity, series_id, season, episode, detail, updated_at, verified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, title = excluded.title, search = excluded.search, year = excluded.year,
           poster = excluded.poster, genres = excluded.genres, anime = excluded.anime, imdb_rating = excluded.imdb_rating,
           popularity = excluded.popularity, series_id = excluded.series_id, season = excluded.season, episode = excluded.episode,
           detail = excluded.detail, updated_at = excluded.updated_at, verified_at = COALESCE(excluded.verified_at, titles.verified_at)",
    )?
    .execute(params![
        record.id,
        record.kind.as_str(),
        record.title,
        search,
        record.year,
        poster,
        genres,
        record.anime,
        record.imdb_rating,
        record.popularity,
        record.series_id(),
        record.season,
        record.episode,
        detail,
        now,
        verified_at,
    ])?;
    conn.prepare_cached("DELETE FROM title_genres WHERE title_id = ?1")?
        .execute([&record.id])?;
    let mut insert = conn.prepare_cached("INSERT INTO title_genres (title_id, genre_id, label) VALUES (?1, ?2, ?3)")?;
    for genre in &normalized {
        insert.execute(params![record.id, genre.id, genre.label])?;
    }
    Ok(())
}

pub(crate) fn repair_genres(conn: &mut Connection) -> AppResult<usize> {
    let alias_list = serde_json::to_string(&ALIAS_IDS).map_err(AppError::internal)?;
    let mut title_ids: Vec<String> = {
        let mut statement = conn.prepare("SELECT DISTINCT title_id FROM title_genres WHERE genre_id IN (SELECT value FROM json_each(?1))")?;
        let rows = statement.query_map([&alias_list], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut seen: HashSet<String> = title_ids.iter().cloned().collect();
    {
        let mut statement = conn.prepare("SELECT DISTINCT title_id FROM title_genres WHERE genre_id = ?1 AND label <> ?2")?;
        for (id, label) in CANONICAL_LABELS {
            let rows = statement.query_map(params![id, label], |row| row.get::<_, String>(0))?;
            for row in rows {
                let title_id = row?;
                if seen.insert(title_id.clone()) {
                    title_ids.push(title_id);
                }
            }
        }
    }
    if title_ids.is_empty() {
        return Ok(0);
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    {
        let mut select_title = tx.prepare("SELECT genres FROM titles WHERE id = ?1")?;
        let mut select_rows = tx.prepare("SELECT label FROM title_genres WHERE title_id = ?1")?;
        let mut update_title = tx.prepare("UPDATE titles SET genres = ?2 WHERE id = ?1")?;
        let mut delete_rows = tx.prepare("DELETE FROM title_genres WHERE title_id = ?1")?;
        let mut insert_row = tx.prepare("INSERT INTO title_genres (title_id, genre_id, label) VALUES (?1, ?2, ?3)")?;
        for title_id in &title_ids {
            let stored_json: Option<String> = select_title.query_row([title_id], |row| row.get(0)).optional()?;
            let Some(stored_json) = stored_json else { continue };
            let mut labels: Vec<String> = serde_json::from_str(&stored_json).map_err(AppError::internal)?;
            let row_labels = select_rows.query_map([title_id], |row| row.get::<_, String>(0))?;
            for label in row_labels {
                labels.push(label?);
            }
            let normalized = normalize(labels.iter().map(String::as_str));
            let canonical_labels: Vec<&str> = normalized.iter().map(|genre| genre.label.as_str()).collect();
            let updated_json = serde_json::to_string(&canonical_labels).map_err(AppError::internal)?;
            if updated_json != stored_json {
                update_title.execute(params![title_id, updated_json])?;
            }
            delete_rows.execute([title_id])?;
            for genre in &normalized {
                insert_row.execute(params![title_id, genre.id, genre.label])?;
            }
        }
    }
    tx.commit()?;
    Ok(title_ids.len())
}

pub(crate) fn detail_fresh(conn: &Connection, id: &str, series_only: bool, metadata_ms: i64) -> AppResult<bool> {
    let row = conn
        .prepare_cached("SELECT kind, verified_at FROM titles WHERE id = ?1")?
        .query_row([id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?)))
        .optional()?;
    let Some((kind, verified_at)) = row else { return Ok(false) };
    Ok(is_fresh(verified_at, metadata_ms) && (!series_only || kind == "series"))
}

pub(crate) fn verified_kind(conn: &Connection, id: &str) -> AppResult<Option<MediaKind>> {
    let kind: Option<String> = conn
        .prepare_cached("SELECT kind FROM titles WHERE id = ?1 AND verified_at IS NOT NULL")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(kind.as_deref().and_then(MediaKind::parse))
}

pub(crate) fn kind_of(conn: &Connection, id: &str) -> AppResult<Option<MediaKind>> {
    let kind: Option<String> = conn
        .prepare_cached("SELECT kind FROM titles WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(kind.as_deref().and_then(MediaKind::parse))
}

pub(crate) fn title_and_year(conn: &Connection, id: &str) -> AppResult<Option<(String, Option<i64>)>> {
    let row = conn
        .prepare_cached("SELECT title, year FROM titles WHERE id = ?1")?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(row)
}

pub(crate) fn runtime_minutes(conn: &Connection, id: &str) -> AppResult<Option<u32>> {
    let minutes: Option<i64> = conn
        .prepare_cached(
            "SELECT COALESCE(json_extract(titles.detail, '$.minutes'), json_extract(series.detail, '$.minutes'))
             FROM titles LEFT JOIN titles AS series ON series.id = titles.series_id WHERE titles.id = ?1",
        )?
        .query_row([id], |row| row.get(0))
        .optional()?
        .flatten();
    Ok(minutes.and_then(|minutes| u32::try_from(minutes).ok()))
}

pub(crate) fn runtime_minutes_batch(conn: &Connection, ids: &[String]) -> AppResult<HashMap<String, u32>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(ids).unwrap_or_default();
    let mut statement = conn.prepare_cached(
        "SELECT titles.id, COALESCE(json_extract(titles.detail, '$.minutes'), json_extract(series.detail, '$.minutes'))
         FROM json_each(?1) AS wanted
         JOIN titles ON titles.id = wanted.value
         LEFT JOIN titles AS series ON series.id = titles.series_id",
    )?;
    let rows = statement.query_map([list], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?)))?;
    let mut minutes = HashMap::with_capacity(ids.len());
    for row in rows {
        let (id, value) = row?;
        if let Some(value) = value.and_then(|value| u32::try_from(value).ok()) {
            minutes.insert(id, value);
        }
    }
    Ok(minutes)
}

pub(crate) fn browsable_count(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM titles WHERE kind <> 'episode'", [], |row| row.get(0))?)
}
