use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use watchit_artwork::Artwork;
use watchit_core::AppResult;

use crate::model::{EpisodeNavigation, EpisodePage};
use crate::store::entry::{ENTRY_COLUMNS, EntryRow, PAGE_SIZE, freshness, images, offset, page_rows};

const EPISODES: &str = "FROM titles WHERE titles.kind = 'episode' AND titles.series_id = ?1";
const NUMBERED: &str = "titles.season IS NOT NULL AND titles.episode IS NOT NULL";
const RANK: &str = "titles.season, titles.episode, titles.id";
const RANK_DESC: &str = "titles.season DESC, titles.episode DESC, titles.id DESC";

pub(crate) struct Position {
    pub series_id: String,
    pub season: i64,
    pub episode: i64,
    pub id: String,
}

pub(crate) fn page(conn: &Connection, artwork: &Artwork, series_id: &str, page: u32, metadata_ms: i64) -> AppResult<EpisodePage> {
    let sql = format!(
        "SELECT {ENTRY_COLUMNS} {EPISODES}
         ORDER BY titles.season IS NULL, titles.season = 0, titles.season, titles.episode IS NULL, titles.episode, titles.id LIMIT ?2 OFFSET ?3"
    );
    let (rows, has_next) = page_rows(&mut *conn.prepare_cached(&sql)?, params![series_id, PAGE_SIZE as i64 + 1, offset(page)])?;
    let images = images(conn, artwork, &rows)?;
    Ok(EpisodePage {
        items: rows.iter().map(|row| row.episode(&images)).collect(),
        page,
        has_next,
        freshness: freshness(&rows, metadata_ms),
        artwork_status: images.status,
    })
}

pub(crate) fn position(conn: &Connection, id: &str) -> AppResult<Option<Position>> {
    Ok(conn
        .prepare_cached("SELECT series_id, season, episode FROM titles WHERE id = ?1 AND kind = 'episode'")?
        .query_row([id], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        })
        .optional()?
        .and_then(|(series_id, season, episode)| {
            Some(Position {
                series_id: series_id?,
                season: season?,
                episode: episode?,
                id: id.to_owned(),
            })
        }))
}

fn season_scope(season: i64) -> &'static str {
    if season == 0 { "titles.season = 0" } else { "titles.season <> 0" }
}

pub(crate) fn neighbour(conn: &Connection, at: &Position, later: bool) -> AppResult<Option<EntryRow>> {
    let (comparison, order) = if later { (">", RANK) } else { ("<", RANK_DESC) };
    let scope = season_scope(at.season);
    let sql = format!(
        "SELECT {ENTRY_COLUMNS} {EPISODES} AND {NUMBERED} AND {scope} AND ({RANK}) {comparison} (?2, ?3, ?4) ORDER BY {order} LIMIT 1"
    );
    Ok(conn
        .prepare_cached(&sql)?
        .query_row(params![at.series_id, at.season, at.episode, at.id], EntryRow::read)
        .optional()?)
}

pub(crate) fn neighbour_id(conn: &Connection, at: &Position) -> AppResult<Option<String>> {
    let scope = season_scope(at.season);
    let sql = format!("SELECT titles.id {EPISODES} AND {NUMBERED} AND {scope} AND ({RANK}) > (?2, ?3, ?4) ORDER BY {RANK} LIMIT 1");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row(params![at.series_id, at.season, at.episode, at.id], |row| row.get(0))
        .optional()?)
}

pub(crate) fn first(conn: &Connection, series_id: &str) -> AppResult<Option<EntryRow>> {
    let sql = format!("SELECT {ENTRY_COLUMNS} {EPISODES} AND {NUMBERED} ORDER BY titles.season = 0, {RANK} LIMIT 1");
    Ok(conn.prepare_cached(&sql)?.query_row([series_id], EntryRow::read).optional()?)
}

pub(crate) fn first_id(conn: &Connection, series_id: &str) -> AppResult<Option<String>> {
    let sql = format!("SELECT titles.id {EPISODES} AND {NUMBERED} ORDER BY titles.season = 0, {RANK} LIMIT 1");
    Ok(conn.prepare_cached(&sql)?.query_row([series_id], |row| row.get(0)).optional()?)
}

pub(crate) fn season_ids(conn: &Connection, series_id: &str, season: i64) -> AppResult<Vec<String>> {
    let sql = format!("SELECT titles.id {EPISODES} AND titles.season = ?2 ORDER BY {RANK}");
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(params![series_id, season], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn season_ids_up_to(conn: &Connection, series_id: &str, season: i64, episode: i64) -> AppResult<Vec<String>> {
    let sql = format!(
        "SELECT titles.id {EPISODES} AND titles.season = ?2 AND titles.episode IS NOT NULL AND titles.episode >= 1 AND titles.episode <= ?3 ORDER BY {RANK}"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(params![series_id, season, episode], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn season_episode_count(conn: &Connection, series_id: &str, season: i64) -> AppResult<i64> {
    let sql = format!("SELECT COUNT(*) {EPISODES} AND titles.season = ?2");
    Ok(conn.prepare_cached(&sql)?.query_row(params![series_id, season], |row| row.get(0))?)
}

pub(crate) fn season_episode_counts(conn: &Connection, series_seasons: &[(String, i64)]) -> AppResult<HashMap<(String, i64), i64>> {
    if series_seasons.is_empty() {
        return Ok(HashMap::new());
    }
    let series_ids: Vec<&str> = series_seasons.iter().map(|(id, _)| id.as_str()).collect();
    let list = serde_json::to_string(&series_ids).unwrap_or_default();
    let sql = "SELECT titles.series_id, titles.season, COUNT(*) FROM titles
         WHERE titles.kind = 'episode' AND titles.series_id IN (SELECT value FROM json_each(?1)) AND titles.season IS NOT NULL
         GROUP BY titles.series_id, titles.season";
    let mut statement = conn.prepare_cached(sql)?;
    let rows = statement.query_map([list], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)))?;
    let mut counts = HashMap::with_capacity(series_seasons.len());
    for row in rows {
        let (series_id, season, count) = row?;
        counts.insert((series_id, season), count);
    }
    Ok(counts)
}

pub(crate) fn season_counts(conn: &Connection, series_ids: &[String]) -> AppResult<HashMap<String, i64>> {
    if series_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = serde_json::to_string(series_ids).unwrap_or_default();
    let sql = format!(
        "SELECT titles.series_id, COUNT(DISTINCT titles.season) FROM titles
         WHERE titles.kind = 'episode' AND titles.series_id IN (SELECT value FROM json_each(?1)) AND {NUMBERED} AND titles.season > 0
         GROUP BY titles.series_id"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map([list], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
    let mut counts = HashMap::with_capacity(series_ids.len());
    for row in rows {
        let (series_id, count) = row?;
        counts.insert(series_id, count);
    }
    Ok(counts)
}

pub(crate) fn navigation(
    conn: &Connection,
    artwork: &Artwork,
    id: &str,
    season: Option<i64>,
    page: Option<u32>,
    metadata_ms: i64,
) -> AppResult<Option<EpisodeNavigation>> {
    let Some(current) = position(conn, id)? else { return Ok(None) };
    let selected = season.unwrap_or(current.season);
    let selected_page = match page {
        Some(page) => page,
        None if selected == current.season => {
            let sql = format!("SELECT COUNT(*) {EPISODES} AND titles.season = ?2 AND titles.episode IS NOT NULL AND ({RANK}) <= (?3, ?4, ?5)");
            let rank: i64 = conn
                .prepare_cached(&sql)?
                .query_row(params![current.series_id, selected, current.season, current.episode, current.id], |row| {
                    row.get(0)
                })?;
            u32::try_from((rank.max(1) + PAGE_SIZE as i64 - 1) / PAGE_SIZE as i64).unwrap_or(1)
        }
        None => 1,
    };
    let sql = format!("SELECT {ENTRY_COLUMNS} {EPISODES} AND titles.season = ?2 AND titles.episode IS NOT NULL ORDER BY {RANK} LIMIT ?3 OFFSET ?4");
    let (rows, has_next) = page_rows(
        &mut *conn.prepare_cached(&sql)?,
        params![current.series_id, selected, PAGE_SIZE as i64 + 1, offset(selected_page)],
    )?;
    let previous = neighbour(conn, &current, false)?;
    let next = neighbour(conn, &current, true)?;
    let sql = format!("SELECT DISTINCT titles.season {EPISODES} AND {NUMBERED} ORDER BY titles.season");
    let mut statement = conn.prepare_cached(&sql)?;
    let seasons = statement
        .query_map([&current.series_id], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    let images = images(conn, artwork, rows.iter().chain(previous.iter()).chain(next.iter()))?;
    Ok(Some(EpisodeNavigation {
        page: EpisodePage {
            items: rows.iter().map(|row| row.episode(&images)).collect(),
            page: selected_page,
            has_next,
            freshness: freshness(&rows, metadata_ms),
            artwork_status: images.status.clone(),
        },
        season: selected,
        seasons,
        previous: previous.map(|row| row.episode(&images)),
        next: next.map(|row| row.episode(&images)),
    }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use watchit_artwork::Artwork;
    use watchit_core::Context;

    use crate::model::{MediaKind, SeriesRef};
    use crate::store::episodes::{neighbour, neighbour_id, page, position};
    use crate::store::record::{Record, save};
    use crate::store::schema;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("watchit-episodes-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn episode_record(series_id: &str, season: i64, episode: i64) -> Record {
        let mut record = Record::new(&format!("{series_id}:{season}:{episode}"), MediaKind::Episode);
        record.title = format!("S{season}E{episode}");
        record.season = Some(season);
        record.episode = Some(episode);
        record.detail.series = Some(SeriesRef {
            id: series_id.to_owned(),
            title: "Series".to_owned(),
            imdb_id: None,
            tmdb_id: None,
        });
        record
    }

    #[tokio::test]
    async fn specials_order_after_regular_seasons_and_do_not_cross_navigation() {
        let dir = temp_dir();
        let context = Context::open(dir.clone()).unwrap();
        let artwork = Artwork::open(&context).unwrap();
        context
            .db
            .run_blocking(|conn| {
                schema::create(conn).unwrap();
                let mut records = Vec::new();
                for episode in 1..=25 {
                    records.push(episode_record("tt100", 0, episode));
                }
                records.push(episode_record("tt100", 1, 1));
                records.push(episode_record("tt100", 1, 2));
                records.push(episode_record("tt100", 2, 1));
                save(conn, &records, Some(1_000)).unwrap();

                let first_page = page(conn, &artwork, "tt100", 1, 86_400_000).unwrap();
                assert_eq!(first_page.items[0].entry.id, "tt100:1:1");
                assert_eq!(first_page.items[1].entry.id, "tt100:1:2");
                assert_eq!(first_page.items[2].entry.id, "tt100:2:1");
                assert_eq!(first_page.items[3].entry.id, "tt100:0:1");

                let s1e1 = position(conn, "tt100:1:1").unwrap().unwrap();
                assert!(neighbour(conn, &s1e1, false).unwrap().is_none());
                assert_eq!(neighbour(conn, &s1e1, true).unwrap().unwrap().id, "tt100:1:2");

                let s1e2 = position(conn, "tt100:1:2").unwrap().unwrap();
                assert_eq!(neighbour_id(conn, &s1e2).unwrap().as_deref(), Some("tt100:2:1"));

                let last_special = position(conn, "tt100:0:25").unwrap().unwrap();
                assert_eq!(neighbour(conn, &last_special, false).unwrap().unwrap().id, "tt100:0:24");
                assert!(neighbour(conn, &last_special, true).unwrap().is_none());
                assert!(neighbour_id(conn, &last_special).unwrap().is_none());
                Ok(())
            })
            .unwrap();
        drop(artwork);
        drop(context);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
