use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use watchit_catalog::{Catalog, EpisodeEntry, SeriesProgress};
use watchit_core::AppResult;

use super::store::{get, get_many};
use crate::ids::episode_position;

struct Opened {
    id: String,
    opened_at: String,
    unfinished: bool,
}

type Position = (i64, i64, String);

fn last_opened(conn: &Connection, profile: i64, series_id: &str) -> AppResult<Option<Opened>> {
    let found = conn
        .prepare_cached(
            "SELECT e.id, e.opened_at, w.id IS NOT NULL
             FROM library_entries e LEFT JOIN watch_progress w ON w.profile_id = e.profile_id AND w.id = e.id
             WHERE e.profile_id = ?1 AND e.series_id = ?2 AND e.opened_at IS NOT NULL
             ORDER BY e.opened_at DESC LIMIT 1",
        )?
        .query_row(params![profile, series_id], |row| {
            Ok(Opened {
                id: row.get(0)?,
                opened_at: row.get(1)?,
                unfinished: row.get(2)?,
            })
        })
        .optional()?;
    Ok(found)
}

fn last_opened_batch(conn: &Connection, profile: i64, series_ids: &[String]) -> AppResult<HashMap<String, Opened>> {
    let marks = vec!["?"; series_ids.len()].join(", ");
    let sql = format!(
        "SELECT series_id, id, opened_at, unfinished FROM (
           SELECT e.series_id, e.id, e.opened_at, (w.id IS NOT NULL) AS unfinished,
             ROW_NUMBER() OVER (PARTITION BY e.series_id ORDER BY e.opened_at DESC) AS rank
           FROM library_entries e
           LEFT JOIN watch_progress w ON w.profile_id = e.profile_id AND w.id = e.id
           WHERE e.profile_id = ? AND e.series_id IN ({marks}) AND e.opened_at IS NOT NULL
         ) WHERE rank = 1"
    );
    let parameters = std::iter::once(rusqlite::types::Value::Integer(profile))
        .chain(series_ids.iter().map(|id| rusqlite::types::Value::Text(id.clone())));
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(params_from_iter(parameters), |row| {
        Ok((
            row.get::<_, String>(0)?,
            Opened {
                id: row.get(1)?,
                opened_at: row.get(2)?,
                unfinished: row.get(3)?,
            },
        ))
    })?;
    let mut result = HashMap::with_capacity(series_ids.len());
    for row in rows {
        let (series_id, opened) = row?;
        result.insert(series_id, opened);
    }
    Ok(result)
}

fn update_furthest(best: &mut Option<Position>, id: String, is_last: bool) {
    let Some((season, episode)) = episode_position(&id) else { return };
    if season == 0 && !is_last {
        return;
    }
    if best.as_ref().is_none_or(|(s, e, other)| (season, episode, &id) > (*s, *e, other)) {
        *best = Some((season, episode, id));
    }
}

fn furthest(conn: &Connection, profile: i64, series_id: &str, last_id: Option<&str>) -> AppResult<Option<Position>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, COALESCE(id = ?3, 0) FROM library_entries WHERE profile_id = ?1 AND series_id = ?2 AND (id = ?3 OR status = 'watched')",
    )?;
    let rows = statement.query_map(params![profile, series_id, last_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
    })?;
    let mut best: Option<Position> = None;
    for row in rows {
        let (id, is_last) = row?;
        update_furthest(&mut best, id, is_last);
    }
    Ok(best)
}

fn furthest_batch(
    conn: &Connection,
    profile: i64,
    series_ids: &[&str],
    opened: &HashMap<String, Opened>,
) -> AppResult<HashMap<String, Position>> {
    if series_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let marks = vec!["?"; series_ids.len()].join(", ");
    let sql = format!(
        "SELECT series_id, id FROM library_entries
         WHERE profile_id = ? AND series_id IN ({marks}) AND status = 'watched'"
    );
    let parameters = std::iter::once(rusqlite::types::Value::Integer(profile))
        .chain(series_ids.iter().map(|id| rusqlite::types::Value::Text((*id).to_owned())));
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(params_from_iter(parameters), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut best: HashMap<String, Option<Position>> = HashMap::with_capacity(series_ids.len());
    for row in rows {
        let (series_id, id) = row?;
        let is_last = opened.get(&series_id).is_some_and(|item| item.id == id);
        update_furthest(best.entry(series_id).or_default(), id, is_last);
    }
    for &series_id in series_ids {
        if let Some(item) = opened.get(series_id) {
            update_furthest(best.entry(series_id.to_owned()).or_default(), item.id.clone(), true);
        }
    }
    Ok(best.into_iter().filter_map(|(id, position)| position.map(|position| (id, position))).collect())
}

fn next_episode_after(conn: &Connection, catalog: &Catalog, series_id: &str, position: Option<&Position>) -> AppResult<Option<String>> {
    let after = position.map(|(season, episode, id)| (*season, *episode, id.as_str()));
    catalog.next_episode_id(conn, series_id, after)
}

fn episode(conn: &Connection, catalog: &Catalog, id: &str) -> AppResult<Option<EpisodeEntry>> {
    Ok(catalog.episode_entries(conn, &[id.to_owned()])?.0.into_iter().next())
}

pub fn series_progress(conn: &Connection, catalog: &Catalog, profile: i64, series_id: &str) -> AppResult<SeriesProgress> {
    let opened = last_opened(conn, profile, series_id)?;
    let last = opened.as_ref().map(|opened| episode(conn, catalog, &opened.id)).transpose()?.flatten();
    let next = match (&opened, &last) {
        (Some(opened), Some(last)) if opened.unfinished => Some(last.clone()),
        _ => match furthest(conn, profile, series_id, opened.as_ref().map(|opened| opened.id.as_str()))? {
            Some((season, episode, id)) => catalog.next_episode(conn, series_id, Some((season, episode, &id)))?,
            None => catalog.next_episode(conn, series_id, None)?,
        },
    };
    let resume = next.as_ref().map(|next| get(conn, profile, &next.entry.id)).transpose()?.flatten();
    let opened_at = last.as_ref().and(opened.map(|opened| opened.opened_at));
    Ok(SeriesProgress {
        last,
        next,
        resume,
        opened_at,
    })
}

pub fn series_progress_batch(
    conn: &Connection,
    catalog: &Catalog,
    profile: i64,
    series_ids: &[String],
) -> AppResult<HashMap<String, SeriesProgress>> {
    if series_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let opened = last_opened_batch(conn, profile, series_ids)?;
    let needs_next: Vec<&str> = series_ids
        .iter()
        .map(String::as_str)
        .filter(|series_id| opened.get(*series_id).is_none_or(|item| !item.unfinished))
        .collect();
    let furthest_by_series = furthest_batch(conn, profile, &needs_next, &opened)?;

    let mut next_ids: HashMap<&str, String> = HashMap::with_capacity(series_ids.len());
    let mut episode_id_set: HashSet<String> = HashSet::with_capacity(series_ids.len() * 2);
    for series_id in series_ids {
        if let Some(item) = opened.get(series_id) {
            episode_id_set.insert(item.id.clone());
            if item.unfinished {
                next_ids.insert(series_id.as_str(), item.id.clone());
                continue;
            }
        }
        if let Some(next_id) = next_episode_after(conn, catalog, series_id, furthest_by_series.get(series_id))? {
            episode_id_set.insert(next_id.clone());
            next_ids.insert(series_id.as_str(), next_id);
        }
    }

    let episode_ids: Vec<String> = episode_id_set.into_iter().collect();
    let episodes_by_id: HashMap<String, EpisodeEntry> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        catalog
            .episode_entries(conn, &episode_ids)?
            .0
            .into_iter()
            .map(|entry| (entry.entry.id.clone(), entry))
            .collect()
    };

    let mut fallback_next: HashMap<&str, Option<EpisodeEntry>> = HashMap::new();
    for series_id in series_ids {
        if let Some(item) = opened.get(series_id)
            && item.unfinished
            && !episodes_by_id.contains_key(&item.id)
        {
            let fallback = match furthest(conn, profile, series_id, Some(&item.id))? {
                Some((season, episode, id)) => catalog.next_episode(conn, series_id, Some((season, episode, &id)))?,
                None => catalog.next_episode(conn, series_id, None)?,
            };
            fallback_next.insert(series_id.as_str(), fallback);
        }
    }

    let resume_ids: Vec<String> = series_ids
        .iter()
        .filter_map(|series_id| {
            if let Some(fallback) = fallback_next.get(series_id.as_str()) {
                return fallback.as_ref().map(|entry| entry.entry.id.clone());
            }
            next_ids
                .get(series_id.as_str())
                .filter(|id| episodes_by_id.contains_key(*id))
                .cloned()
        })
        .collect();
    let resumes = get_many(conn, profile, &resume_ids)?;

    let mut result = HashMap::with_capacity(series_ids.len());
    for series_id in series_ids {
        let opened_item = opened.get(series_id);
        let last = opened_item.and_then(|item| episodes_by_id.get(&item.id).cloned());
        let next = if let Some(fallback) = fallback_next.remove(series_id.as_str()) {
            fallback
        } else {
            next_ids
                .get(series_id.as_str())
                .and_then(|id| episodes_by_id.get(id).cloned())
        };
        let resume = next.as_ref().and_then(|entry| resumes.get(&entry.entry.id).copied());
        let opened_at = last.as_ref().and_then(|_| opened_item.map(|item| item.opened_at.clone()));
        result.insert(
            series_id.clone(),
            SeriesProgress {
                last,
                next,
                resume,
                opened_at,
            },
        );
    }
    Ok(result)
}
