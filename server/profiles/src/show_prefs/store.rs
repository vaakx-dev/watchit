use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use watchit_core::AppResult;

use super::types::{ShowPreferences, ShowPreferencesPatch, normalize_series_id};
use crate::clock::now_ms;

pub const TABLE: &str = "
  CREATE TABLE IF NOT EXISTS show_preferences (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    series_id TEXT NOT NULL,
    audio_lang TEXT,
    subtitle_lang TEXT,
    subtitle_offset_ms INTEGER NOT NULL DEFAULT 0,
    playback_rate REAL NOT NULL DEFAULT 1.0,
    preferred_group TEXT,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, series_id)
  ) WITHOUT ROWID;
";

fn load(conn: &Connection, profile: i64, series_id: &str) -> AppResult<Option<ShowPreferences>> {
    let mut query = conn.prepare_cached(
        "SELECT audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at
         FROM show_preferences WHERE profile_id = ?1 AND series_id = ?2",
    )?;
    let found = query
        .query_row(params![profile, series_id], |row| {
            let rate: f64 = row.get(3)?;
            Ok(ShowPreferences {
                series_id: series_id.to_owned(),
                audio_lang: row.get(0)?,
                subtitle_lang: row.get(1)?,
                subtitle_offset_ms: row.get(2)?,
                playback_rate: rate as f32,
                preferred_group: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .optional()?;
    Ok(found)
}

pub fn get(conn: &Connection, profile: i64, raw_series_id: &str) -> AppResult<ShowPreferences> {
    let series_id = normalize_series_id(raw_series_id)?;
    Ok(load(conn, profile, &series_id)?.unwrap_or_else(|| ShowPreferences::defaults(series_id)))
}

pub fn update(
    conn: &mut Connection,
    profile: i64,
    raw_series_id: &str,
    patch: &ShowPreferencesPatch,
) -> AppResult<ShowPreferences> {
    let series_id = normalize_series_id(raw_series_id)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = load(&tx, profile, &series_id)?.unwrap_or_else(|| ShowPreferences::defaults(series_id.clone()));
    let next = current.apply(patch, now_ms())?;
    tx.prepare_cached(
        "INSERT INTO show_preferences (profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(profile_id, series_id) DO UPDATE SET
           audio_lang = excluded.audio_lang,
           subtitle_lang = excluded.subtitle_lang,
           subtitle_offset_ms = excluded.subtitle_offset_ms,
           playback_rate = excluded.playback_rate,
           preferred_group = excluded.preferred_group,
           updated_at = excluded.updated_at",
    )?
    .execute(params![
        profile,
        next.series_id,
        next.audio_lang,
        next.subtitle_lang,
        next.subtitle_offset_ms,
        f64::from(next.playback_rate),
        next.preferred_group,
        next.updated_at,
    ])?;
    tx.commit()?;
    Ok(next)
}
