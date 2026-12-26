use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use watchit_core::AppResult;

use crate::clock::now_iso;
use watchit_catalog::SavedPosition;

pub const TABLE: &str = "
  CREATE TABLE IF NOT EXISTS watch_progress (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position_seconds REAL NOT NULL CHECK (position_seconds >= 0),
    duration_seconds REAL NOT NULL CHECK (duration_seconds > 0),
    updated_at TEXT NOT NULL,
    PRIMARY KEY (profile_id, id)
  ) WITHOUT ROWID;
";

pub fn get(conn: &Connection, profile: i64, id: &str) -> AppResult<Option<SavedPosition>> {
    let found = conn
        .prepare_cached("SELECT position_seconds, duration_seconds FROM watch_progress WHERE profile_id = ?1 AND id = ?2")?
        .query_row(params![profile, id], |row| {
            Ok(SavedPosition {
                position_seconds: row.get(0)?,
                duration_seconds: row.get(1)?,
            })
        })
        .optional()?;
    Ok(found)
}

pub fn get_many(conn: &Connection, profile: i64, ids: &[String]) -> AppResult<HashMap<String, SavedPosition>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let marks = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT id, position_seconds, duration_seconds FROM watch_progress WHERE profile_id = ? AND id IN ({marks})"
    );
    let parameters = std::iter::once(rusqlite::types::Value::Integer(profile))
        .chain(ids.iter().map(|id| rusqlite::types::Value::Text(id.clone())));
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(params_from_iter(parameters), |row| {
        Ok((
            row.get::<_, String>(0)?,
            SavedPosition {
                position_seconds: row.get(1)?,
                duration_seconds: row.get(2)?,
            },
        ))
    })?;
    let mut positions = HashMap::with_capacity(ids.len());
    for row in rows {
        let (id, position) = row?;
        positions.insert(id, position);
    }
    Ok(positions)
}

pub fn put(conn: &Connection, profile: i64, id: &str, position: f64, duration: f64) -> AppResult<()> {
    conn.prepare_cached(
        "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(profile_id, id) DO UPDATE SET position_seconds = excluded.position_seconds,
           duration_seconds = excluded.duration_seconds, updated_at = excluded.updated_at",
    )?
    .execute(params![profile, id, position, duration, now_iso()])
    .map_err(crate::write_error)?;
    Ok(())
}

pub fn forget(conn: &Connection, profile: i64, id: &str) -> AppResult<()> {
    conn.prepare_cached("DELETE FROM watch_progress WHERE profile_id = ?1 AND id = ?2")?
        .execute(params![profile, id])?;
    Ok(())
}

pub fn list_series_episodes(conn: &Connection, profile: i64, series_id: &str) -> AppResult<Vec<(String, SavedPosition)>> {
    let prefix = format!("{series_id}:%");
    let mut statement = conn.prepare_cached(
        "SELECT id, position_seconds, duration_seconds FROM watch_progress
         WHERE profile_id = ?1 AND id LIKE ?2
         ORDER BY id",
    )?;
    let rows = statement.query_map(params![profile, prefix], |row| {
        Ok((
            row.get::<_, String>(0)?,
            SavedPosition {
                position_seconds: row.get(1)?,
                duration_seconds: row.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn forget_series_episodes(conn: &Connection, profile: i64, series_id: &str) -> AppResult<()> {
    let prefix = format!("{series_id}:%");
    conn.prepare_cached("DELETE FROM watch_progress WHERE profile_id = ?1 AND id LIKE ?2")?
        .execute(params![profile, prefix])?;
    Ok(())
}
