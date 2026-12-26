use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupLibrary {
    #[serde(default)]
    pub entries: Vec<BackupEntry>,
    #[serde(default)]
    pub progress: Vec<BackupProgress>,
    #[serde(default)]
    pub duel_results: Vec<BackupDuelResult>,
    #[serde(default)]
    pub duel_skips: Vec<BackupDuelSkip>,
    #[serde(default)]
    pub ranking_system: Option<String>,
    #[serde(default)]
    pub season_ratings: Vec<BackupSeasonRating>,
    #[serde(default)]
    pub status_times: Vec<BackupStatusTime>,
    #[serde(default)]
    pub show_preferences: Vec<BackupShowPreference>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub id: String,
    pub series_id: Option<String>,
    pub rating: Option<f64>,
    pub status: Option<String>,
    pub favorite: bool,
    pub recommended: bool,
    pub saved: bool,
    pub opened_at: Option<String>,
    pub position: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupProgress {
    pub id: String,
    pub position_seconds: f64,
    pub duration_seconds: f64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupDuelResult {
    pub first: String,
    pub second: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupDuelSkip {
    pub first: String,
    pub second: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSeasonRating {
    pub series_id: String,
    pub season: i64,
    pub rating: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupStatusTime {
    pub id: String,
    pub changed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupShowPreference {
    pub series_id: String,
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_offset_ms: i64,
    pub playback_rate: f64,
    pub preferred_group: Option<String>,
    pub updated_at: i64,
}

fn table_exists(conn: &Connection, name: &str) -> AppResult<bool> {
    let found: Option<i64> = conn
        .prepare_cached("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?
        .query_row([name], |row| row.get(0))
        .optional()?;
    Ok(found.is_some())
}

fn import_error(error: rusqlite::Error) -> AppError {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        return AppError::bad_request("Invalid library entry or watch progress in backup.");
    }
    error.into()
}

pub fn export(conn: &Connection, profile_id: i64) -> AppResult<BackupLibrary> {
    let entries = {
        let mut stmt = conn.prepare(
            "SELECT id, series_id, rating, status, favorite, recommended, saved, opened_at, position
             FROM library_entries WHERE profile_id = ?1",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupEntry {
                id: row.get(0)?,
                series_id: row.get(1)?,
                rating: row.get(2)?,
                status: row.get(3)?,
                favorite: row.get::<_, i64>(4)? != 0,
                recommended: row.get::<_, i64>(5)? != 0,
                saved: row.get::<_, i64>(6)? != 0,
                opened_at: row.get(7)?,
                position: row.get(8)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let progress = {
        let mut stmt = conn.prepare(
            "SELECT id, position_seconds, duration_seconds, updated_at
             FROM watch_progress WHERE profile_id = ?1",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupProgress {
                id: row.get(0)?,
                position_seconds: row.get(1)?,
                duration_seconds: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let duel_results = if table_exists(conn, "duel_results")? {
        let mut stmt = conn.prepare(
            "SELECT first, second, score FROM duel_results WHERE profile_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupDuelResult {
                first: row.get(0)?,
                second: row.get(1)?,
                score: row.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let duel_skips = if table_exists(conn, "duel_skips")? {
        let mut stmt = conn.prepare(
            "SELECT first, second FROM duel_skips WHERE profile_id = ?1 ORDER BY first, second",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupDuelSkip {
                first: row.get(0)?,
                second: row.get(1)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let ranking_system = if table_exists(conn, "ranking_systems")? {
        conn.prepare("SELECT system FROM ranking_systems WHERE profile_id = ?1")?
            .query_row([profile_id], |row| row.get(0))
            .optional()?
    } else {
        None
    };

    let season_ratings = if table_exists(conn, "season_ratings")? {
        let mut stmt = conn.prepare(
            "SELECT series_id, season, rating FROM season_ratings WHERE profile_id = ?1 ORDER BY series_id, season",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupSeasonRating {
                series_id: row.get(0)?,
                season: row.get(1)?,
                rating: row.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let status_times = if table_exists(conn, "library_status_times")? {
        let mut stmt = conn.prepare(
            "SELECT id, changed_at FROM library_status_times WHERE profile_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupStatusTime {
                id: row.get(0)?,
                changed_at: row.get(1)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let show_preferences = if table_exists(conn, "show_preferences")? {
        let mut stmt = conn.prepare(
            "SELECT series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at
             FROM show_preferences WHERE profile_id = ?1 ORDER BY series_id",
        )?;
        let rows = stmt.query_map([profile_id], |row| {
            Ok(BackupShowPreference {
                series_id: row.get(0)?,
                audio_lang: row.get(1)?,
                subtitle_lang: row.get(2)?,
                subtitle_offset_ms: row.get(3)?,
                playback_rate: row.get(4)?,
                preferred_group: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    Ok(BackupLibrary {
        entries,
        progress,
        duel_results,
        duel_skips,
        ranking_system,
        season_ratings,
        status_times,
        show_preferences,
    })
}

pub fn restore(tx: &Connection, profile_id: i64, library: BackupLibrary) -> AppResult<()> {
    {
        let mut stmt = tx.prepare(
            "INSERT INTO library_entries (profile_id, id, series_id, rating, status, favorite, recommended, saved, opened_at, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (profile_id, id) DO UPDATE SET
               series_id = excluded.series_id,
               rating = excluded.rating,
               status = excluded.status,
               favorite = excluded.favorite,
               recommended = excluded.recommended,
               saved = excluded.saved,
               opened_at = excluded.opened_at,
               position = excluded.position",
        )?;
        for entry in library.entries {
            stmt.execute(params![
                profile_id,
                entry.id,
                entry.series_id,
                entry.rating,
                entry.status,
                i64::from(entry.favorite),
                i64::from(entry.recommended),
                i64::from(entry.saved),
                entry.opened_at,
                entry.position,
            ])
            .map_err(import_error)?;
        }
    }
    if !library.status_times.is_empty() && table_exists(tx, "library_status_times")? {
        let mut stmt = tx.prepare(
            "INSERT INTO library_status_times (profile_id, id, changed_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (profile_id, id) DO UPDATE SET changed_at = excluded.changed_at",
        )?;
        for item in library.status_times {
            stmt.execute(params![profile_id, item.id, item.changed_at])
                .map_err(import_error)?;
        }
    }
    {
        let mut stmt = tx.prepare(
            "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (profile_id, id) DO UPDATE SET
               position_seconds = excluded.position_seconds,
               duration_seconds = excluded.duration_seconds,
               updated_at = excluded.updated_at",
        )?;
        for item in library.progress {
            stmt.execute(params![
                profile_id,
                item.id,
                item.position_seconds,
                item.duration_seconds,
                item.updated_at,
            ])
            .map_err(import_error)?;
        }
    }
    if !library.duel_results.is_empty() && table_exists(tx, "duel_results")? {
        tx.prepare("DELETE FROM duel_results WHERE profile_id = ?1")?
            .execute([profile_id])?;
        let mut stmt = tx.prepare(
            "INSERT INTO duel_results (profile_id, first, second, score) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for item in library.duel_results {
            stmt.execute(params![profile_id, item.first, item.second, item.score])
                .map_err(import_error)?;
        }
    }
    if !library.duel_skips.is_empty() && table_exists(tx, "duel_skips")? {
        let mut stmt = tx.prepare(
            "INSERT INTO duel_skips (profile_id, first, second) VALUES (?1, ?2, ?3)
             ON CONFLICT (profile_id, first, second) DO NOTHING",
        )?;
        for item in library.duel_skips {
            stmt.execute(params![profile_id, item.first, item.second])
                .map_err(import_error)?;
        }
    }
    if let Some(system) = library.ranking_system
        && table_exists(tx, "ranking_systems")?
    {
        tx.prepare(
            "INSERT INTO ranking_systems (profile_id, system) VALUES (?1, ?2)
             ON CONFLICT (profile_id) DO UPDATE SET system = excluded.system",
        )?
        .execute(params![profile_id, system])
        .map_err(import_error)?;
    }
    if !library.season_ratings.is_empty() && table_exists(tx, "season_ratings")? {
        let mut stmt = tx.prepare(
            "INSERT INTO season_ratings (profile_id, series_id, season, rating) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (profile_id, series_id, season) DO UPDATE SET rating = excluded.rating",
        )?;
        for item in library.season_ratings {
            stmt.execute(params![profile_id, item.series_id, item.season, item.rating])
                .map_err(import_error)?;
        }
    }
    if !library.show_preferences.is_empty() && table_exists(tx, "show_preferences")? {
        let mut stmt = tx.prepare(
            "INSERT INTO show_preferences (profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (profile_id, series_id) DO UPDATE SET
               audio_lang = excluded.audio_lang,
               subtitle_lang = excluded.subtitle_lang,
               subtitle_offset_ms = excluded.subtitle_offset_ms,
               playback_rate = excluded.playback_rate,
               preferred_group = excluded.preferred_group,
               updated_at = excluded.updated_at",
        )?;
        for item in library.show_preferences {
            stmt.execute(params![
                profile_id,
                item.series_id,
                item.audio_lang,
                item.subtitle_lang,
                item.subtitle_offset_ms,
                item.playback_rate,
                item.preferred_group,
                item.updated_at,
            ])
            .map_err(import_error)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use rusqlite::Connection;

    use super::{
        BackupDuelResult, BackupDuelSkip, BackupEntry, BackupLibrary, BackupProgress, BackupSeasonRating, BackupShowPreference,
        BackupStatusTime, export, restore,
    };
    use crate::{entries, progress, rankings, seasons};

    const SHOW_PREFS_TABLE: &str = "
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

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE profiles (id INTEGER PRIMARY KEY);
             INSERT INTO profiles (id) VALUES (1), (2);",
        )
        .unwrap();
        conn.execute_batch(entries::TABLE).unwrap();
        conn.execute_batch(progress::TABLE).unwrap();
        conn.execute_batch(seasons::TABLE).unwrap();
        conn.execute_batch(rankings::duels::TABLE).unwrap();
        conn.execute_batch(rankings::system::TABLE).unwrap();
        conn.execute_batch(SHOW_PREFS_TABLE).unwrap();
        conn
    }

    #[test]
    fn export_and_restore_roundtrip_and_constraint_rejection() {
        let conn = memory_db();
        let original = BackupLibrary {
            entries: vec![BackupEntry {
                id: "tt0133093".into(),
                series_id: None,
                rating: Some(4.5),
                status: Some("watching".into()),
                favorite: true,
                recommended: false,
                saved: true,
                opened_at: Some("2026-01-01T00:00:00.000Z".into()),
                position: Some(3),
            }],
            progress: vec![BackupProgress {
                id: "tt0133093".into(),
                position_seconds: 420.0,
                duration_seconds: 8160.0,
                updated_at: "2026-01-01T00:00:00.000Z".into(),
            }],
            duel_results: vec![BackupDuelResult {
                first: "tt0133093".into(),
                second: "tt0234215".into(),
                score: 1.0,
            }],
            duel_skips: vec![BackupDuelSkip {
                first: "tt0133093".into(),
                second: "tt0242653".into(),
            }],
            ranking_system: Some("duels".into()),
            season_ratings: vec![BackupSeasonRating {
                series_id: "tt0903747".into(),
                season: 1,
                rating: 5.0,
            }],
            status_times: vec![BackupStatusTime {
                id: "tt0133093".into(),
                changed_at: "2026-01-02T00:00:00.000Z".into(),
            }],
            show_preferences: vec![BackupShowPreference {
                series_id: "tt0903747".into(),
                audio_lang: Some("ja".into()),
                subtitle_lang: Some("en".into()),
                subtitle_offset_ms: 150,
                playback_rate: 1.25,
                preferred_group: Some("SubsPlease".into()),
                updated_at: 1735689600000,
            }],
        };

        restore(&conn, 1, original).unwrap();
        let exported = export(&conn, 1).unwrap();
        assert_eq!(exported.entries.len(), 1);
        assert_eq!(exported.entries[0].id, "tt0133093");
        assert_eq!(exported.entries[0].rating, Some(4.5));
        assert!(exported.entries[0].favorite);
        assert!(exported.entries[0].saved);
        assert_eq!(exported.progress.len(), 1);
        assert_eq!(exported.progress[0].position_seconds, 420.0);
        assert_eq!(exported.duel_results.len(), 1);
        assert_eq!(exported.duel_results[0].score, 1.0);
        assert_eq!(exported.duel_skips.len(), 1);
        assert_eq!(exported.ranking_system.as_deref(), Some("duels"));
        assert_eq!(exported.season_ratings.len(), 1);
        assert_eq!(exported.season_ratings[0].rating, 5.0);
        assert_eq!(exported.status_times.len(), 1);
        assert_eq!(exported.status_times[0].changed_at, "2026-01-02T00:00:00.000Z");
        assert_eq!(exported.show_preferences.len(), 1);
        assert_eq!(exported.show_preferences[0].preferred_group.as_deref(), Some("SubsPlease"));

        restore(&conn, 2, exported).unwrap();
        let profile_two = export(&conn, 2).unwrap();
        assert_eq!(profile_two.entries.len(), 1);
        assert_eq!(profile_two.progress.len(), 1);
        assert_eq!(profile_two.duel_results.len(), 1);
        assert_eq!(profile_two.duel_skips.len(), 1);
        assert_eq!(profile_two.ranking_system.as_deref(), Some("duels"));
        assert_eq!(profile_two.season_ratings.len(), 1);
        assert_eq!(profile_two.status_times.len(), 1);
        assert_eq!(profile_two.show_preferences.len(), 1);

        let legacy = BackupLibrary::default();
        restore(&conn, 2, legacy).unwrap();
        assert_eq!(export(&conn, 2).unwrap().duel_results.len(), 1);

        let invalid = BackupLibrary {
            entries: vec![BackupEntry {
                id: "tt0133093".into(),
                series_id: None,
                rating: Some(9.0),
                status: None,
                favorite: false,
                recommended: false,
                saved: false,
                opened_at: None,
                position: None,
            }],
            ..BackupLibrary::default()
        };
        let error = restore(&conn, 1, invalid).unwrap_err();
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }
}
