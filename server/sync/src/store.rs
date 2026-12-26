use axum::http::StatusCode;
use rand::RngExt;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use watchit_core::{AppError, AppResult};

use crate::clock::now_ms;

pub const PAIRING_TOKEN_TTL_MS: i64 = 15 * 60_000;
const ENROLL_FREE_ATTEMPTS: i64 = 5;
const ENROLL_FIRST_LOCK_MS: i64 = 30_000;
const ENROLL_LONGEST_LOCK_MS: i64 = 15 * 60_000;

pub const TABLES: &str = "
  CREATE TABLE IF NOT EXISTS sync_device (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device_id TEXT NOT NULL,
    device_name TEXT NOT NULL,
    pairing_token TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    pairing_token_created_at INTEGER NOT NULL DEFAULT 0
  );
  CREATE TABLE IF NOT EXISTS pairing_attempts (
    scope TEXT PRIMARY KEY,
    failures INTEGER NOT NULL,
    locked_until INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS paired_devices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    lan_urls_json TEXT NOT NULL,
    tailscale_url TEXT,
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS sync_peers (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    peer_id TEXT NOT NULL,
    name TEXT NOT NULL,
    token TEXT NOT NULL,
    lan_urls_json TEXT NOT NULL,
    tailscale_url TEXT,
    prefer_pc_on_lan INTEGER NOT NULL DEFAULT 1,
    last_synced_at INTEGER,
    active_transport TEXT NOT NULL DEFAULT 'offline',
    active_url TEXT
  );
  CREATE TABLE IF NOT EXISTS sync_cursors (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    token_hash TEXT NOT NULL,
    sent_revision INTEGER NOT NULL,
    received_revision INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS sync_state (
    entity_type TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    payload_json TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    revision INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (entity_type, entity_key)
  ) WITHOUT ROWID;
  CREATE INDEX IF NOT EXISTS sync_state_updated ON sync_state(updated_at);
";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalDevice {
    pub device_id: String,
    pub device_name: String,
    pub pairing_token: String,
    pub created_at: i64,
    pub pairing_token_created_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub lan_urls: Vec<String>,
    pub tailscale_url: Option<String>,
    pub created_at: i64,
    pub last_seen_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Lan,
    Tailscale,
    Offline,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lan => "lan",
            Self::Tailscale => "tailscale",
            Self::Offline => "offline",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "lan" => Self::Lan,
            "tailscale" => Self::Tailscale,
            _ => Self::Offline,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyncPeer {
    pub peer_id: String,
    pub name: String,
    pub token: String,
    pub lan_urls: Vec<String>,
    pub tailscale_url: Option<String>,
    pub prefer_pc_on_lan: bool,
    pub last_synced_at: Option<i64>,
    pub active_transport: Transport,
    pub active_url: Option<String>,
}

fn random_hex(bytes: usize) -> String {
    let mut raw = vec![0u8; bytes];
    rand::rng().fill(&mut raw[..]);
    hex::encode(raw)
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "android") {
                "Watchit Android".to_owned()
            } else {
                "Watchit PC".to_owned()
            }
        })
}

pub(crate) fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let exists: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

pub fn create_tables(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(TABLES)?;
    if !conn.column_exists(None, c"sync_device", c"pairing_token_created_at")? {
        conn.execute_batch("ALTER TABLE sync_device ADD COLUMN pairing_token_created_at INTEGER NOT NULL DEFAULT 0")?;
        conn.execute(
            "UPDATE sync_device SET pairing_token_created_at = created_at WHERE pairing_token_created_at = 0",
            [],
        )?;
    }
    let tx = conn.unchecked_transaction()?;
    if let Some(token) = tx.query_row("SELECT pairing_token FROM sync_device", [], |row| row.get::<_, String>(0)).optional()?
        && tx.execute("DELETE FROM paired_devices WHERE token_hash = ?1", [hash_token(&token)])? > 0
    {
        rotate_pairing_token(&tx)?;
    }
    tx.commit()?;
    if !conn.column_exists(None, c"sync_state", c"revision")? {
        conn.execute_batch("ALTER TABLE sync_state ADD COLUMN revision INTEGER NOT NULL DEFAULT 1")?;
    }
    conn.execute_batch("CREATE INDEX IF NOT EXISTS sync_state_revision ON sync_state(revision)")?;
    Ok(())
}

pub fn ensure_device(conn: &Connection) -> AppResult<LocalDevice> {
    let existing = conn
        .prepare_cached(
            "SELECT device_id, device_name, pairing_token, created_at,
                    CASE WHEN pairing_token_created_at > 0 THEN pairing_token_created_at ELSE created_at END
             FROM sync_device WHERE id = 1",
        )?
        .query_row([], |row| {
            Ok(LocalDevice {
                device_id: row.get(0)?,
                device_name: row.get(1)?,
                pairing_token: row.get(2)?,
                created_at: row.get(3)?,
                pairing_token_created_at: row.get(4)?,
            })
        })
        .optional()?;
    if let Some(device) = existing {
        return Ok(device);
    }
    let now = now_ms();
    let device = LocalDevice {
        device_id: random_hex(16),
        device_name: default_device_name(),
        pairing_token: random_hex(32),
        created_at: now,
        pairing_token_created_at: now,
    };
    conn.execute(
        "INSERT INTO sync_device (id, device_id, device_name, pairing_token, created_at, pairing_token_created_at)
         VALUES (1, ?1, ?2, ?3, ?4, ?5)",
        params![
            device.device_id,
            device.device_name,
            device.pairing_token,
            device.created_at,
            device.pairing_token_created_at,
        ],
    )?;
    Ok(device)
}

pub fn ensure_fresh_pairing_token(conn: &Connection) -> AppResult<LocalDevice> {
    let mut device = ensure_device(conn)?;
    if now_ms().saturating_sub(device.pairing_token_created_at) >= PAIRING_TOKEN_TTL_MS {
        device.pairing_token = rotate_pairing_token(conn)?;
        device.pairing_token_created_at = now_ms();
    }
    Ok(device)
}

pub fn rotate_pairing_token(conn: &Connection) -> AppResult<String> {
    let token = random_hex(32);
    let now = now_ms();
    conn.execute(
        "UPDATE sync_device SET pairing_token = ?1, pairing_token_created_at = ?2 WHERE id = 1",
        params![&token, now],
    )?;
    Ok(token)
}

fn paired_from_row(row: &Row) -> rusqlite::Result<PairedDevice> {
    let lan_json: String = row.get(2)?;
    let lan_urls: Vec<String> = serde_json::from_str(&lan_json).unwrap_or_default();
    Ok(PairedDevice {
        id: row.get(0)?,
        name: row.get(1)?,
        lan_urls,
        tailscale_url: row.get(3)?,
        created_at: row.get(4)?,
        last_seen_at: row.get(5)?,
    })
}

pub fn list_paired_devices(conn: &Connection) -> AppResult<Vec<PairedDevice>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, name, lan_urls_json, tailscale_url, created_at, last_seen_at
         FROM paired_devices ORDER BY last_seen_at DESC, id ASC",
    )?;
    let rows = statement.query_map([], paired_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn enroll_lock_ms(failures: i64) -> i64 {
    let doublings = (failures - ENROLL_FREE_ATTEMPTS).clamp(0, 16) as u32;
    (ENROLL_FIRST_LOCK_MS * 2_i64.pow(doublings)).min(ENROLL_LONGEST_LOCK_MS)
}

fn enroll_locked_error(until: i64, now: i64) -> AppError {
    let seconds = (until - now + 999) / 1000;
    AppError::new(
        StatusCode::TOO_MANY_REQUESTS,
        format!("Too many failed pairing attempts. Try again in {seconds} seconds."),
    )
    .retry_after(seconds as u64)
}

fn enroll_scopes(client: &str) -> Vec<String> {
    if client == "global" {
        vec!["global".to_owned()]
    } else {
        vec!["global".to_owned(), format!("client:{client}")]
    }
}

fn enroll_locked_until(conn: &Connection, scope: &str) -> AppResult<i64> {
    Ok(conn
        .prepare_cached("SELECT locked_until FROM pairing_attempts WHERE scope = ?1")?
        .query_row([scope], |row| row.get(0))
        .optional()?
        .unwrap_or(0))
}

fn record_enroll_failure(conn: &Connection, scope: &str, now: i64) -> AppResult<i64> {
    let failures: i64 = conn.query_row(
        "INSERT INTO pairing_attempts (scope, failures, locked_until) VALUES (?1, 1, 0)
         ON CONFLICT(scope) DO UPDATE SET failures = failures + 1 RETURNING failures",
        [scope],
        |row| row.get(0),
    )?;
    if failures >= ENROLL_FREE_ATTEMPTS {
        conn.execute(
            "UPDATE pairing_attempts SET locked_until = ?1 WHERE scope = ?2",
            params![now + enroll_lock_ms(failures), scope],
        )?;
    }
    Ok(failures)
}

pub fn enroll_device(conn: &mut Connection, code: &str, id: &str, name: &str) -> AppResult<String> {
    enroll_device_for_client(conn, code, id, name, "global")
}

pub fn enroll_device_for_client(
    conn: &mut Connection,
    code: &str,
    id: &str,
    name: &str,
    client: &str,
) -> AppResult<String> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let now = now_ms();
    let scopes = enroll_scopes(client);
    let mut until = 0;
    for scope in &scopes {
        until = until.max(enroll_locked_until(&tx, scope)?);
    }
    if until > now {
        return Err(enroll_locked_error(until, now));
    }
    let device = ensure_device(&tx)?;
    if code != device.pairing_token {
        let mut failures = 0;
        for scope in &scopes {
            failures = failures.max(record_enroll_failure(&tx, scope, now)?);
        }
        tx.commit()?;
        if failures >= ENROLL_FREE_ATTEMPTS {
            return Err(enroll_locked_error(now + enroll_lock_ms(failures), now));
        }
        return Err(AppError::unauthorized("Invalid pairing code."));
    }
    if now.saturating_sub(device.pairing_token_created_at) >= PAIRING_TOKEN_TTL_MS {
        return Err(AppError::unauthorized("Pairing code has expired. Generate a new code from PC Settings."));
    }
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) {
        return Err(AppError::bad_request("Invalid device ID."));
    }
    for scope in &scopes {
        tx.execute("DELETE FROM pairing_attempts WHERE scope = ?1", [scope])?;
    }
    let token = random_hex(32);
    tx.execute(
        "INSERT INTO paired_devices (id, name, token_hash, lan_urls_json, created_at, last_seen_at)
         VALUES (?1, ?2, ?3, '[]', ?4, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, token_hash = excluded.token_hash,
             created_at = excluded.created_at, last_seen_at = excluded.last_seen_at",
        params![id, name.trim(), hash_token(&token), now],
    )?;
    tx.commit()?;
    Ok(token)
}

pub fn authenticate_peer_token(
    conn: &Connection,
    token: &str,
    peer_id: Option<&str>,
    peer_name: Option<&str>,
) -> AppResult<Option<String>> {
    let name = peer_name.map(str::trim).filter(|name| !name.is_empty());
    Ok(conn.query_row(
        "UPDATE paired_devices SET name = COALESCE(?1, name), last_seen_at = ?2
         WHERE token_hash = ?3 AND (?4 IS NULL OR id = ?4) RETURNING id",
        params![name, now_ms(), hash_token(token), peer_id],
        |row| row.get(0),
    ).optional()?)
}

pub fn revoke_paired_device(conn: &mut Connection, id: &str) -> AppResult<bool> {
    let tx = conn.transaction()?;
    let revoked = tx.execute("DELETE FROM paired_devices WHERE id = ?1", [id])? > 0;
    if revoked {
        rotate_pairing_token(&tx)?;
    }
    tx.commit()?;
    Ok(revoked)
}

pub fn load_peer(conn: &Connection) -> AppResult<Option<SyncPeer>> {
    conn.prepare_cached(
        "SELECT peer_id, name, token, lan_urls_json, tailscale_url, prefer_pc_on_lan,
                last_synced_at, active_transport, active_url
         FROM sync_peers WHERE id = 1",
    )?
    .query_row([], |row| {
        let lan_json: String = row.get(3)?;
        let lan_urls: Vec<String> = serde_json::from_str(&lan_json).unwrap_or_default();
        let transport: String = row.get(7)?;
        Ok(SyncPeer {
            peer_id: row.get(0)?,
            name: row.get(1)?,
            token: row.get(2)?,
            lan_urls,
            tailscale_url: row.get(4)?,
            prefer_pc_on_lan: row.get::<_, i64>(5)? != 0,
            last_synced_at: row.get(6)?,
            active_transport: Transport::parse(&transport),
            active_url: row.get(8)?,
        })
    })
    .optional()
    .map_err(AppError::from)
}

pub fn pair_peer(conn: &Connection, peer: &SyncPeer) -> AppResult<()> {
    let lan_json = serde_json::to_string(&peer.lan_urls).map_err(AppError::internal)?;
    conn.execute(
        "INSERT INTO sync_peers (id, peer_id, name, token, lan_urls_json, tailscale_url, prefer_pc_on_lan, last_synced_at, active_transport, active_url)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET
           peer_id = excluded.peer_id,
           name = excluded.name,
           token = excluded.token,
           lan_urls_json = excluded.lan_urls_json,
           tailscale_url = excluded.tailscale_url,
           prefer_pc_on_lan = excluded.prefer_pc_on_lan,
           last_synced_at = excluded.last_synced_at,
           active_transport = excluded.active_transport,
           active_url = excluded.active_url",
        params![
            peer.peer_id,
            peer.name,
            peer.token,
            lan_json,
            peer.tailscale_url,
            if peer.prefer_pc_on_lan { 1i64 } else { 0i64 },
            peer.last_synced_at,
            peer.active_transport.as_str(),
            peer.active_url,
        ],
    )?;
    Ok(())
}

pub fn update_config(conn: &Connection, peer: &SyncPeer) -> AppResult<()> {
    conn.execute(
        "UPDATE sync_peers SET prefer_pc_on_lan = ?1, lan_urls_json = ?2, tailscale_url = ?3,
         active_url = ?4, active_transport = CASE WHEN ?4 IS NULL THEN 'offline' ELSE active_transport END
         WHERE token = ?5",
        params![peer.prefer_pc_on_lan, serde_json::to_string(&peer.lan_urls).map_err(AppError::internal)?,
            peer.tailscale_url, peer.active_url, peer.token],
    )?;
    Ok(())
}

pub fn update_connection(conn: &Connection, peer: &SyncPeer) -> AppResult<bool> {
    let changed = conn.execute(
        "UPDATE sync_peers SET active_transport = ?1, active_url = ?2, last_synced_at = COALESCE(?3, last_synced_at)
         WHERE token = ?4 AND lan_urls_json = ?5 AND tailscale_url IS ?6",
        params![peer.active_transport.as_str(), peer.active_url, peer.last_synced_at, peer.token,
            serde_json::to_string(&peer.lan_urls).map_err(AppError::internal)?, peer.tailscale_url],
    )?;
    Ok(changed > 0)
}

pub fn delete_peer(conn: &Connection) -> AppResult<()> {
    conn.execute("DELETE FROM sync_peers WHERE id = 1", [])?;
    Ok(())
}
