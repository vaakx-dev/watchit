use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupLibrary {
    #[serde(default)]
    pub entries: Vec<BackupEntry>,
    #[serde(default)]
    pub progress: Vec<BackupProgress>,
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

    Ok(BackupLibrary { entries, progress })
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use rusqlite::Connection;

    use super::{BackupEntry, BackupLibrary, BackupProgress, export, restore};
    use crate::{entries, progress};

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

        restore(&conn, 2, exported).unwrap();
        let profile_two = export(&conn, 2).unwrap();
        assert_eq!(profile_two.entries.len(), 1);
        assert_eq!(profile_two.progress.len(), 1);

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
            progress: Vec::new(),
        };
        let error = restore(&conn, 1, invalid).unwrap_err();
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }
}
