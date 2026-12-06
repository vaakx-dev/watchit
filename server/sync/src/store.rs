use rand::RngExt;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use watchit_core::{AppError, AppResult};

use crate::clock::now_ms;

pub const TABLES: &str = "
  CREATE TABLE IF NOT EXISTS sync_device (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device_id TEXT NOT NULL,
    device_name TEXT NOT NULL,
    pairing_token TEXT NOT NULL,
    created_at INTEGER NOT NULL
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
  CREATE TABLE IF NOT EXISTS sync_state (
    entity_type TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    payload_json TEXT,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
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

pub fn create_tables(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(TABLES)?;
    Ok(())
}

pub fn ensure_device(conn: &Connection) -> AppResult<LocalDevice> {
    let existing = conn
        .prepare_cached("SELECT device_id, device_name, pairing_token, created_at FROM sync_device WHERE id = 1")?
        .query_row([], |row| {
            Ok(LocalDevice {
                device_id: row.get(0)?,
                device_name: row.get(1)?,
                pairing_token: row.get(2)?,
                created_at: row.get(3)?,
            })
        })
        .optional()?;
    if let Some(device) = existing {
        return Ok(device);
    }
    let device = LocalDevice {
        device_id: random_hex(16),
        device_name: default_device_name(),
        pairing_token: random_hex(32),
        created_at: now_ms(),
    };
    conn.execute(
        "INSERT INTO sync_device (id, device_id, device_name, pairing_token, created_at) VALUES (1, ?1, ?2, ?3, ?4)",
        params![device.device_id, device.device_name, device.pairing_token, device.created_at],
    )?;
    Ok(device)
}

pub fn rotate_pairing_token(conn: &Connection) -> AppResult<String> {
    let token = random_hex(32);
    conn.execute("UPDATE sync_device SET pairing_token = ?1 WHERE id = 1", [&token])?;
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

pub fn authenticate_peer_token(
    conn: &Connection,
    token: &str,
    peer_id: Option<&str>,
    peer_name: Option<&str>,
) -> AppResult<Option<String>> {
    if token.is_empty() {
        return Ok(None);
    }
    let token_hash = hash_token(token);
    let now = now_ms();
    let existing: Option<String> = conn
        .prepare_cached("SELECT id FROM paired_devices WHERE token_hash = ?1")?
        .query_row([&token_hash], |row| row.get(0))
        .optional()?;
    if let Some(id) = existing {
        if let Some(name) = peer_name.filter(|name| !name.trim().is_empty()) {
            conn.execute(
                "UPDATE paired_devices SET name = ?1, last_seen_at = ?2 WHERE id = ?3",
                params![name.trim(), now, id],
            )?;
        } else {
            conn.execute("UPDATE paired_devices SET last_seen_at = ?1 WHERE id = ?2", params![now, id])?;
        }
        return Ok(Some(id));
    }
    let device = ensure_device(conn)?;
    if token != device.pairing_token {
        return Ok(None);
    }
    let id = peer_id
        .filter(|id| !id.trim().is_empty())
        .map(|id| id.trim().to_owned())
        .unwrap_or_else(|| format!("peer-{}", &token_hash[..12]));
    let name = peer_name
        .filter(|name| !name.trim().is_empty())
        .map(|name| name.trim().to_owned())
        .unwrap_or_else(|| "Paired Device".to_owned());
    conn.execute(
        "INSERT INTO paired_devices (id, name, token_hash, lan_urls_json, tailscale_url, created_at, last_seen_at)
         VALUES (?1, ?2, ?3, '[]', NULL, ?4, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, token_hash = excluded.token_hash, last_seen_at = excluded.last_seen_at",
        params![id, name, token_hash, now],
    )?;
    Ok(Some(id))
}

pub fn revoke_paired_device(conn: &Connection, id: &str) -> AppResult<bool> {
    let token_hash: Option<String> = conn
        .prepare_cached("SELECT token_hash FROM paired_devices WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let Some(token_hash) = token_hash else {
        return Ok(false);
    };
    conn.execute("DELETE FROM paired_devices WHERE id = ?1", [id])?;
    let device = ensure_device(conn)?;
    if hash_token(&device.pairing_token) == token_hash {
        rotate_pairing_token(conn)?;
    }
    Ok(true)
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

pub fn save_peer(conn: &Connection, peer: &SyncPeer) -> AppResult<()> {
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

pub fn delete_peer(conn: &Connection) -> AppResult<()> {
    conn.execute("DELETE FROM sync_peers WHERE id = 1", [])?;
    Ok(())
}
