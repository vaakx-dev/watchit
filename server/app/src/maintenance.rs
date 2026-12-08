use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use watchit_core::{AppError, AppResult, Context, Viewer};

const BACKUP_APP: &str = "watchit";
const BACKUP_FORMAT: u32 = 1;
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const MACHINE_LOCAL_KEYS: &[&str] = &["download_dir", "torrent_port", "update_channel"];
const CACHE_FOLDERS: &[&str] = &["artwork", "playback/subtitles", "playback/sessions", "cache", "temp"];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupEnvelope {
    app: String,
    format: u32,
    exported_at: u64,
    #[serde(default)]
    settings: Value,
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

#[derive(Debug, Serialize)]
struct CacheClearResponse {
    ok: bool,
    freed_bytes: u64,
}

pub fn router(context: Context) -> Router {
    Router::new()
        .route("/api/backup/export", get(export_backup))
        .route("/api/backup/import", post(import_backup))
        .route("/api/cache/clear", post(clear_cache))
        .route("/api/settings/reset", post(reset_settings))
        .with_state(context)
}

async fn export_backup(State(context): State<Context>, viewer: Viewer) -> AppResult<Json<BackupEnvelope>> {
    let profile_id = viewer.profile;
    let envelope = context
        .db
        .run(move |conn| build_backup_envelope(conn, profile_id))
        .await?;
    Ok(Json(envelope))
}

async fn import_backup(State(context): State<Context>, viewer: Viewer, body: Bytes) -> AppResult<Json<ImportResponse>> {
    let envelope = parse_backup_bytes(&body)?;
    let profile_id = viewer.profile;
    let response = context
        .db
        .run(move |conn| apply_backup_envelope(conn, profile_id, envelope))
        .await?;
    Ok(Json(response))
}

async fn clear_cache(State(context): State<Context>) -> AppResult<Json<CacheClearResponse>> {
    let root = context.paths.root().to_path_buf();
    let freed_bytes = tokio::task::spawn_blocking(move || clear_cache_dirs(&root))
        .await
        .map_err(AppError::internal)?;
    Ok(Json(CacheClearResponse { ok: true, freed_bytes }))
}

async fn reset_settings(State(context): State<Context>) -> AppResult<Json<Value>> {
    let fallback_dir = context.paths.root().join("downloads");
    let updated = context
        .db
        .run(move |conn| reset_torrent_settings(conn, &fallback_dir))
        .await?;
    Ok(Json(updated))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn strip_machine_local(value: &Value) -> Value {
    let Some(map) = value.as_object() else {
        return Value::Object(Map::new());
    };
    let mut cleaned = map.clone();
    for key in MACHINE_LOCAL_KEYS {
        cleaned.remove(*key);
    }
    Value::Object(cleaned)
}

fn merge_preserving_machine_local(existing: Option<&Value>, incoming: &Value) -> Value {
    let mut merged = incoming.as_object().cloned().unwrap_or_default();
    if let Some(local) = existing.and_then(Value::as_object) {
        for key in MACHINE_LOCAL_KEYS {
            if let Some(value) = local.get(*key) {
                merged.insert((*key).to_string(), value.clone());
            } else {
                merged.remove(*key);
            }
        }
    }
    Value::Object(merged)
}

fn build_backup_envelope(conn: &mut Connection, profile_id: i64) -> AppResult<BackupEnvelope> {
    let settings = load_raw_settings(conn)?
        .map(|value| strip_machine_local(&value))
        .unwrap_or_else(|| json!({}));

    let mut entries = Vec::new();
    if table_exists(conn, "library_entries") {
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
    if table_exists(conn, "watch_progress") {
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

    Ok(BackupEnvelope {
        app: BACKUP_APP.to_string(),
        format: BACKUP_FORMAT,
        exported_at: now_secs(),
        settings,
        library: BackupLibrary { entries, progress },
    })
}

fn parse_backup_bytes(bytes: &[u8]) -> AppResult<BackupEnvelope> {
    let stripped = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let envelope: BackupEnvelope = serde_json::from_slice(stripped)
        .map_err(|error| AppError::bad_request(format!("Invalid backup file: {error}")))?;
    if envelope.app != BACKUP_APP {
        return Err(AppError::bad_request("This file is not a Watchit backup."));
    }
    if envelope.format > BACKUP_FORMAT {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            format!(
                "This backup uses a newer format (v{}). Update Watchit before importing.",
                envelope.format
            ),
        ));
    }
    if envelope.format == 0 {
        return Err(AppError::bad_request("Unsupported backup format."));
    }
    Ok(envelope)
}

fn apply_backup_envelope(conn: &mut Connection, profile_id: i64, envelope: BackupEnvelope) -> AppResult<ImportResponse> {
    let mut restored_settings = false;
    if table_exists(conn, "torrent_settings")
        && envelope.settings.as_object().is_some_and(|map| !map.is_empty())
    {
        let existing = load_raw_settings(conn)?;
        let merged = merge_preserving_machine_local(existing.as_ref(), &envelope.settings);
        let serialized = serde_json::to_string(&merged).map_err(AppError::internal)?;
        conn.execute(
            "INSERT INTO torrent_settings (id, value) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET value = excluded.value",
            [serialized],
        )?;
        restored_settings = true;
    }

    let tx = conn.transaction()?;
    let mut restored_entries = 0;
    if table_exists(&tx, "library_entries") {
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
        for entry in &envelope.library.entries {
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
            ])?;
            restored_entries += 1;
        }
    }

    let mut restored_progress = 0;
    if table_exists(&tx, "watch_progress") {
        let mut stmt = tx.prepare(
            "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (profile_id, id) DO UPDATE SET
               position_seconds = excluded.position_seconds,
               duration_seconds = excluded.duration_seconds,
               updated_at = excluded.updated_at",
        )?;
        for item in &envelope.library.progress {
            if item.position_seconds >= 0.0 && item.duration_seconds > 0.0 {
                stmt.execute(params![
                    profile_id,
                    item.id,
                    item.position_seconds,
                    item.duration_seconds,
                    item.updated_at,
                ])?;
                restored_progress += 1;
            }
        }
    }
    tx.commit()?;

    Ok(ImportResponse {
        ok: true,
        restored_entries,
        restored_progress,
        restored_settings,
    })
}

fn load_raw_settings(conn: &Connection) -> AppResult<Option<Value>> {
    if !table_exists(conn, "torrent_settings") {
        return Ok(None);
    }
    let raw: Option<String> = conn
        .query_row("SELECT value FROM torrent_settings WHERE id = 1", [], |row| row.get(0))
        .optional()?;
    raw.map(|text| serde_json::from_str(&text).map_err(AppError::internal))
        .transpose()
}

fn reset_torrent_settings(conn: &mut Connection, fallback_dir: &Path) -> AppResult<Value> {
    let existing = load_raw_settings(conn)?;
    let download_dir = existing
        .as_ref()
        .and_then(|value| value.get("download_dir"))
        .and_then(Value::as_str)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| fallback_dir.to_path_buf());
    let defaults = watchit_torrents::Settings::defaults(download_dir);
    let value = serde_json::to_value(&defaults).map_err(AppError::internal)?;
    if table_exists(conn, "torrent_settings") {
        let serialized = serde_json::to_string(&defaults).map_err(AppError::internal)?;
        conn.execute(
            "INSERT INTO torrent_settings (id, value) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET value = excluded.value",
            [serialized],
        )?;
    }
    Ok(value)
}

fn clear_cache_dirs(root: &Path) -> u64 {
    let mut freed = 0u64;
    for relative in CACHE_FOLDERS {
        let target = root.join(relative);
        if !target.exists() {
            continue;
        }
        freed = freed.saturating_add(remove_children_best_effort(&target));
    }
    freed
}

fn remove_children_best_effort(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut freed = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            freed = freed.saturating_add(remove_children_best_effort(&path));
            let _ = fs::remove_dir(&path);
        } else {
            let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            if fs::remove_file(&path).is_ok() {
                freed = freed.saturating_add(size);
            }
        }
    }
    freed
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

    #[test]
    fn preserves_machine_local_overrides_on_import() {
        let existing = json!({
            "download_dir": "D:\\LocalDownloads",
            "torrent_port": 51413,
            "max_active": 3
        });
        let incoming = json!({
            "download_dir": "/other/machine/path",
            "max_active": 6,
            "auto_remove_watched": false
        });
        let merged = merge_preserving_machine_local(Some(&existing), &incoming);
        assert_eq!(merged["download_dir"], "D:\\LocalDownloads");
        assert_eq!(merged["torrent_port"], 51413);
        assert_eq!(merged["max_active"], 6);
        assert_eq!(merged["auto_remove_watched"], false);
    }

    #[test]
    fn strips_machine_local_keys_on_export() {
        let raw = json!({
            "download_dir": "D:\\SecretPath",
            "torrent_port": 51413,
            "update_channel": "nightly",
            "max_active": 5
        });
        let exported = strip_machine_local(&raw);
        assert!(exported.get("download_dir").is_none());
        assert!(exported.get("torrent_port").is_none());
        assert!(exported.get("update_channel").is_none());
        assert_eq!(exported["max_active"], 5);
    }

    #[test]
    fn clears_cache_files_and_counts_freed_bytes() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("watchit-cache-clear-{nanos}"));
        let artwork = root.join("artwork");
        fs::create_dir_all(&artwork).unwrap();
        fs::write(artwork.join("poster.webp"), vec![1u8; 1024]).unwrap();

        let freed = clear_cache_dirs(&root);
        assert_eq!(freed, 1024);
        assert!(artwork.exists());
        assert!(!artwork.join("poster.webp").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
