use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use watchit_core::{AppError, AppResult, Viewer};
use watchit_torrents::{Settings, Torrents};

const BACKUP_APP: &str = "watchit";
const BACKUP_FORMAT: u32 = 1;
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupEnvelope {
    app: String,
    format: u32,
    exported_at: u64,
    #[serde(default)]
    settings: Map<String, Value>,
    #[serde(default)]
    library: BackupLibrary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BackupLibrary {
    #[serde(default)]
    entries: Vec<BackupEntry>,
    #[serde(default)]
    progress: Vec<BackupProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupEntry {
    id: String,
    series_id: Option<String>,
    rating: Option<f64>,
    status: Option<String>,
    favorite: bool,
    recommended: bool,
    saved: bool,
    opened_at: Option<String>,
    position: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupProgress {
    id: String,
    position_seconds: f64,
    duration_seconds: f64,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct ImportResponse {
    ok: bool,
    restored_entries: usize,
    restored_progress: usize,
    restored_settings: bool,
}

pub fn router(torrents: Torrents) -> Router {
    Router::new()
        .route("/api/backup/export", get(export_backup))
        .route("/api/backup/import", post(import_backup))
        .route("/api/settings/reset", post(reset_settings))
        .with_state(torrents)
}

async fn export_backup(State(torrents): State<Torrents>, viewer: Viewer) -> AppResult<Json<BackupEnvelope>> {
    let transfers = torrents.transfers().await?;
    let db = transfers.db.clone();
    db.run(move |conn| {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let settings = transfers.settings().portable()?;
        let library = export_library(&tx, viewer.profile)?;
        tx.commit()?;
        Ok(Json(BackupEnvelope {
            app: BACKUP_APP.to_string(),
            format: BACKUP_FORMAT,
            exported_at: now_secs(),
            settings,
            library,
        }))
    })
    .await
}

async fn import_backup(State(torrents): State<Torrents>, viewer: Viewer, body: Bytes) -> AppResult<Json<ImportResponse>> {
    let BackupEnvelope { settings, library, .. } = parse_backup_bytes(&body)?;
    let response = ImportResponse {
        ok: true,
        restored_entries: library.entries.len(),
        restored_progress: library.progress.len(),
        restored_settings: !settings.is_empty(),
    };
    let transfers = torrents.transfers().await?;
    if response.restored_settings {
        transfers
            .change_settings(
                move |current| Settings::from_backup(current.download_dir.clone(), settings),
                move |tx| restore_library(tx, viewer.profile, library),
            )
            .await?;
    } else {
        transfers
            .db
            .run(move |conn| {
                let tx = conn.transaction()?;
                restore_library(&tx, viewer.profile, library)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
    }
    Ok(Json(response))
}

async fn reset_settings(State(torrents): State<Torrents>) -> AppResult<Json<Settings>> {
    torrents
        .transfers()
        .await?
        .change_settings(|current| Ok(Settings::defaults(current.download_dir.clone())), |_| Ok(()))
        .await
        .map(Json)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn export_library(conn: &Connection, profile_id: i64) -> AppResult<BackupLibrary> {
    let mut entries = Vec::new();
    {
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
        for row in rows {
            entries.push(row?);
        }
    }

    let mut progress = Vec::new();
    {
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
        for row in rows {
            progress.push(row?);
        }
    }
    Ok(BackupLibrary { entries, progress })
}

fn parse_backup_bytes(bytes: &[u8]) -> AppResult<BackupEnvelope> {
    let stripped = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let envelope: BackupEnvelope =
        serde_json::from_slice(stripped).map_err(|error| AppError::bad_request(format!("Invalid backup file: {error}")))?;
    if envelope.app != BACKUP_APP {
        return Err(AppError::bad_request("This file is not a Watchit backup."));
    }
    if envelope.format > BACKUP_FORMAT {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            format!("This backup uses a newer format (v{}). Update Watchit before importing.", envelope.format),
        ));
    }
    if envelope.format == 0 {
        return Err(AppError::bad_request("Unsupported backup format."));
    }
    Ok(envelope)
}

fn import_error(error: rusqlite::Error) -> AppError {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        return AppError::bad_request("Invalid library entry or watch progress in backup.");
    }
    error.into()
}

fn restore_library(tx: &Connection, profile_id: i64, library: BackupLibrary) -> AppResult<()> {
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
    use super::*;

    #[test]
    fn parses_backup_with_utf8_bom_and_rejects_newer_or_foreign_formats() {
        let valid = b"\xEF\xBB\xBF{\"app\":\"watchit\",\"format\":1,\"exported_at\":123,\"settings\":{\"max_active\":4}}";
        let parsed = parse_backup_bytes(valid).unwrap();
        assert_eq!(parsed.app, "watchit");
        assert_eq!(parsed.format, 1);

        let foreign = b"{\"app\":\"other\",\"format\":1,\"exported_at\":1}";
        assert!(parse_backup_bytes(foreign).is_err());

        let newer = b"{\"app\":\"watchit\",\"format\":2,\"exported_at\":1}";
        let err = parse_backup_bytes(newer).unwrap_err();
        assert!(err.to_string().contains("newer format"));
    }
}
