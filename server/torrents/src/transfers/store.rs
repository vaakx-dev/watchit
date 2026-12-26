use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::{Connection, Row, Transaction, params};
use watchit_core::{AppError, AppResult};

use super::model::Kind;
use super::record::{FileRecord, Record};

pub struct PendingSave {
    pub record: Record,
    pub files: Option<Vec<FileRecord>>,
    pub rank: Option<i64>,
}

pub fn create_tables(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS transfers (
            info_hash TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            title_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            paused INTEGER NOT NULL,
            added_at INTEGER NOT NULL,
            last_used_at INTEGER NOT NULL,
            uploaded_bytes INTEGER NOT NULL,
            seeded_seconds INTEGER NOT NULL,
            trackers TEXT NOT NULL,
            error TEXT,
            picks TEXT NOT NULL,
            download_dir TEXT NOT NULL,
            notify_when_ready INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS transfer_files (
            info_hash TEXT NOT NULL REFERENCES transfers (info_hash) ON DELETE CASCADE,
            file_index INTEGER NOT NULL,
            name TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            title_id TEXT,
            PRIMARY KEY (info_hash, file_index)
        );
        CREATE INDEX IF NOT EXISTS transfer_files_title ON transfer_files (title_id);
        CREATE TABLE IF NOT EXISTS transfer_replacements (
            original TEXT NOT NULL REFERENCES transfers (info_hash) ON DELETE CASCADE,
            replacement TEXT NOT NULL REFERENCES transfers (info_hash) ON DELETE CASCADE,
            PRIMARY KEY (original, replacement)
        );
        CREATE TABLE IF NOT EXISTS pinned_hashes (
            info_hash TEXT PRIMARY KEY REFERENCES transfers (info_hash) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS pending_deletions (
            path TEXT PRIMARY KEY,
            stop_dir TEXT NOT NULL
        );",
    )?;
    if !conn.prepare("SELECT * FROM transfers")?.column_names().contains(&"isolated") {
        conn.execute("ALTER TABLE transfers ADD COLUMN isolated INTEGER NOT NULL DEFAULT 0", [])?;
    }
    Ok(())
}

fn json<T: serde::de::DeserializeOwned>(text: String) -> rusqlite::Result<T> {
    serde_json::from_str(&text).map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error)))
}

fn unsigned(row: &Row, column: &str) -> rusqlite::Result<u64> {
    Ok(row.get::<_, i64>(column)?.max(0) as u64)
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn record(row: &Row) -> rusqlite::Result<Record> {
    Ok(Record {
        info_hash: row.get("info_hash")?,
        name: row.get("name")?,
        title_id: row.get("title_id")?,
        kind: Kind::parse(&row.get::<_, String>("kind")?),
        paused: row.get("paused")?,
        added_at: row.get("added_at")?,
        last_used_at: row.get("last_used_at")?,
        uploaded_bytes: unsigned(row, "uploaded_bytes")?,
        seeded_seconds: unsigned(row, "seeded_seconds")?,
        trackers: json(row.get("trackers")?)?,
        error: row.get("error")?,
        picks: json(row.get("picks")?)?,
        download_dir: PathBuf::from(row.get::<_, String>("download_dir")?),
        isolated: row.get("isolated")?,
        notify_when_ready: row.get("notify_when_ready")?,
        pinned: row.get::<_, i64>("pinned")? != 0,
    })
}

fn file(row: &Row) -> rusqlite::Result<(String, FileRecord)> {
    Ok((
        row.get("info_hash")?,
        FileRecord {
            index: unsigned(row, "file_index")? as usize,
            name: row.get("name")?,
            size_bytes: unsigned(row, "size_bytes")?,
            title_id: row.get("title_id")?,
        },
    ))
}

pub fn load(conn: &Connection) -> AppResult<Vec<(Record, Vec<FileRecord>)>> {
    let records = conn
        .prepare(
            "SELECT transfers.*, CASE WHEN pinned_hashes.info_hash IS NOT NULL THEN 1 ELSE 0 END AS pinned
             FROM transfers
             LEFT JOIN pinned_hashes ON pinned_hashes.info_hash = transfers.info_hash
             ORDER BY transfers.added_at",
        )?
        .query_map([], record)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut files_by_hash: HashMap<String, Vec<FileRecord>> = HashMap::with_capacity(records.len());
    let mut statement = conn.prepare("SELECT * FROM transfer_files ORDER BY file_index")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (hash, item) = file(row)?;
        files_by_hash.entry(hash).or_default().push(item);
    }
    Ok(records
        .into_iter()
        .map(|record| {
            let own = files_by_hash.remove(&record.info_hash).unwrap_or_default();
            (record, own)
        })
        .collect())
}

fn save_in_tx(tx: &Transaction<'_>, record: &Record, files: Option<&[FileRecord]>, rank: Option<i64>) -> AppResult<()> {
    let trackers = serde_json::to_string(&record.trackers).map_err(AppError::internal)?;
    let picks = serde_json::to_string(&record.picks).map_err(AppError::internal)?;
    tx.prepare_cached(
        "INSERT INTO transfers (info_hash, name, title_id, kind, paused, added_at, last_used_at, uploaded_bytes, seeded_seconds, trackers, error, picks, download_dir, notify_when_ready, isolated)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT (info_hash) DO UPDATE SET name = excluded.name, title_id = excluded.title_id, kind = excluded.kind,
            paused = excluded.paused, last_used_at = excluded.last_used_at, uploaded_bytes = excluded.uploaded_bytes,
            seeded_seconds = excluded.seeded_seconds, trackers = excluded.trackers,
            error = excluded.error, picks = excluded.picks, download_dir = excluded.download_dir,
            notify_when_ready = excluded.notify_when_ready",
    )?
    .execute(params![
        record.info_hash,
        record.name,
        record.title_id,
        record.kind.as_str(),
        record.paused,
        record.added_at,
        record.last_used_at,
        signed(record.uploaded_bytes),
        signed(record.seeded_seconds),
        trackers,
        record.error,
        picks,
        record.download_dir.to_string_lossy(),
        record.notify_when_ready,
        record.isolated
    ])?;
    if let Some(rank) = rank {
        crate::queue::save_rank(tx, &record.info_hash, rank)?;
    }
    if let Some(files) = files {
        tx.prepare_cached("DELETE FROM transfer_files WHERE info_hash = ?1")?
            .execute([&record.info_hash])?;
        let mut insert = tx.prepare_cached(
            "INSERT INTO transfer_files (info_hash, file_index, name, size_bytes, title_id) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for file in files {
            insert.execute(params![
                record.info_hash,
                signed(file.index as u64),
                file.name,
                signed(file.size_bytes),
                file.title_id
            ])?;
        }
    }
    Ok(())
}

pub fn save(conn: &Connection, record: &Record, files: Option<&[FileRecord]>, rank: Option<i64>) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    save_in_tx(&tx, record, files, rank)?;
    tx.commit()?;
    Ok(())
}

pub fn save_batch(conn: &Connection, items: &[PendingSave]) -> AppResult<()> {
    if items.is_empty() {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    for item in items {
        save_in_tx(&tx, &item.record, item.files.as_deref(), item.rank)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn delete(conn: &Connection, info_hash: &str) -> AppResult<()> {
    conn.execute("DELETE FROM transfers WHERE info_hash = ?1", [info_hash])?;
    Ok(())
}

pub fn set_pinned(conn: &Connection, info_hash: &str, pinned: bool) -> AppResult<()> {
    if pinned {
        conn.execute("INSERT OR IGNORE INTO pinned_hashes (info_hash) VALUES (?1)", [info_hash])?;
    } else {
        conn.execute("DELETE FROM pinned_hashes WHERE info_hash = ?1", [info_hash])?;
    }
    Ok(())
}

pub fn load_pending_deletions(conn: &Connection) -> AppResult<Vec<super::cleanup::PendingDeletion>> {
    let mut statement = conn.prepare("SELECT path, stop_dir FROM pending_deletions")?;
    let rows = statement
        .query_map([], |row| {
            Ok(super::cleanup::PendingDeletion {
                path: PathBuf::from(row.get::<_, String>("path")?),
                stop_dir: PathBuf::from(row.get::<_, String>("stop_dir")?),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn add_pending_deletions(conn: &Connection, items: &[super::cleanup::PendingDeletion]) -> AppResult<()> {
    if items.is_empty() {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        let mut statement = tx.prepare_cached(
            "INSERT OR REPLACE INTO pending_deletions (path, stop_dir) VALUES (?1, ?2)",
        )?;
        for item in items {
            statement.execute(params![item.path.to_string_lossy(), item.stop_dir.to_string_lossy()])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn remove_pending_deletions(conn: &Connection, items: &[super::cleanup::PendingDeletion]) -> AppResult<()> {
    if items.is_empty() {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        let mut statement = tx.prepare_cached("DELETE FROM pending_deletions WHERE path = ?1")?;
        for item in items {
            statement.execute([item.path.to_string_lossy()])?;
        }
    }
    tx.commit()?;
    Ok(())
}
