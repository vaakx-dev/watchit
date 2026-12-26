mod entities;

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use watchit_core::AppResult;

use crate::clock::now_ms;
use entities::{ENTITY_PROFILE, apply_entity_mutation, collect_live_entities, validate_record};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRecord {
    pub entity_type: String,
    pub entity_key: String,
    pub payload_json: Option<String>,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

type EntityKey = (String, String);
type TrackedRow = (Option<String>, i64, Option<i64>);

fn current_revision(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COALESCE(MAX(revision), 0) FROM sync_state", [], |row| row.get(0))?)
}

fn capture_local_changes(tx: &Connection, now: i64, revision: i64) -> AppResult<()> {
    let live = collect_live_entities(tx)?;
    let mut version = now;
    let mut tracked: BTreeMap<EntityKey, TrackedRow> = BTreeMap::new();
    {
        let mut statement = tx.prepare(
            "SELECT entity_type, entity_key, payload_json, updated_at, deleted_at FROM sync_state",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                (
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ),
            ))
        })?;
        for row in rows {
            let (key, value) = row?;
            version = version.max(value.1.saturating_add(1));
            tracked.insert(key, value);
        }
    }

    let mut upsert = tx.prepare(
        "INSERT INTO sync_state (entity_type, entity_key, payload_json, updated_at, deleted_at, revision)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5)
         ON CONFLICT(entity_type, entity_key) DO UPDATE SET
           payload_json = excluded.payload_json,
           updated_at = excluded.updated_at,
           deleted_at = NULL,
           revision = excluded.revision",
    )?;
    for (key, payload_json) in &live {
        let unchanged = tracked
            .get(key)
            .is_some_and(|(stored, _, deleted_at)| deleted_at.is_none() && stored.as_deref() == Some(payload_json.as_str()));
        if !unchanged {
            upsert.execute(params![&key.0, &key.1, payload_json, version, revision])?;
        }
    }
    drop(upsert);

    let mut tombstone = tx.prepare(
        "UPDATE sync_state SET payload_json = NULL, updated_at = ?1, deleted_at = ?1, revision = ?4
         WHERE entity_type = ?2 AND entity_key = ?3",
    )?;
    for (key, (_, _, deleted_at)) in &tracked {
        if deleted_at.is_none() && !live.contains_key(key) {
            tombstone.execute(params![version, &key.0, &key.1, revision])?;
        }
    }
    Ok(())
}

pub fn refresh_local_state(conn: &mut Connection, now: i64) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    capture_local_changes(&tx, now, current_revision(&tx)? + 1)?;
    tx.commit()?;
    Ok(())
}

fn export_changes_since(conn: &Connection, since_revision: i64) -> AppResult<Vec<SyncRecord>> {
    let mut statement = conn.prepare_cached(
        "SELECT entity_type, entity_key, payload_json, updated_at, deleted_at
         FROM sync_state
         WHERE revision > ?1
         ORDER BY revision ASC, entity_type ASC, entity_key ASC",
    )?;
    let records = statement
        .query_map([since_revision], |row| {
            Ok(SyncRecord {
                entity_type: row.get(0)?,
                entity_key: row.get(1)?,
                payload_json: row.get(2)?,
                updated_at: row.get(3)?,
                deleted_at: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(records)
}

pub fn export_changes(conn: &mut Connection, since_revision: i64) -> AppResult<(i64, Vec<SyncRecord>)> {
    exchange_changes(conn, &[], since_revision)
}

fn incoming_wins(local: Option<&TrackedRow>, incoming: &SyncRecord) -> bool {
    let Some((local_payload, local_updated, local_deleted)) = local else {
        return true;
    };
    if incoming.updated_at > *local_updated {
        return true;
    }
    if incoming.updated_at < *local_updated {
        return false;
    }
    if incoming.deleted_at.is_some() != local_deleted.is_some() {
        return incoming.deleted_at.is_none();
    }
    incoming.payload_json.as_deref() > local_payload.as_deref()
}

fn apply_incoming(tx: &Connection, incoming: &[SyncRecord], revision: i64) -> AppResult<usize> {
    if incoming.is_empty() {
        return Ok(0);
    }

    for record in incoming {
        validate_record(record)?;
    }

    let tombstoned_profiles: HashSet<String> = incoming
        .iter()
        .filter(|record| record.entity_type == ENTITY_PROFILE && record.deleted_at.is_some())
        .map(|record| record.entity_key.trim().to_lowercase())
        .collect();

    let mut ordered: Vec<&SyncRecord> = incoming.iter().collect();
    ordered.sort_by_key(|record| {
        if record.entity_type == ENTITY_PROFILE {
            if record.deleted_at.is_none() { 0u8 } else { 1u8 }
        } else {
            2u8
        }
    });

    let mut applied = 0usize;
    for record in ordered {
        let local: Option<TrackedRow> = tx
            .query_row(
                "SELECT payload_json, updated_at, deleted_at FROM sync_state
                 WHERE entity_type = ?1 AND entity_key = ?2",
                params![record.entity_type, record.entity_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if !incoming_wins(local.as_ref(), record) {
            continue;
        }
        apply_entity_mutation(tx, record, &tombstoned_profiles)?;
        tx.execute(
            "INSERT INTO sync_state (entity_type, entity_key, payload_json, updated_at, deleted_at, revision)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(entity_type, entity_key) DO UPDATE SET
               payload_json = excluded.payload_json,
               updated_at = excluded.updated_at,
               deleted_at = excluded.deleted_at,
               revision = excluded.revision",
            params![
                record.entity_type,
                record.entity_key,
                record.payload_json,
                record.updated_at,
                record.deleted_at,
                revision,
            ],
        )?;
        applied += 1;
    }
    Ok(applied)
}

pub(crate) fn has_profile_changes(records: &[SyncRecord]) -> bool {
    records.iter().any(|record| record.entity_type == ENTITY_PROFILE)
}

fn merge(tx: &Connection, incoming: &[SyncRecord], now: i64) -> AppResult<usize> {
    let revision = current_revision(tx)? + 1;
    capture_local_changes(tx, now, revision)?;
    apply_incoming(tx, incoming, revision)
}

pub fn apply_changes(conn: &mut Connection, incoming: &[SyncRecord]) -> AppResult<usize> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let applied = merge(&tx, incoming, now_ms())?;
    tx.commit()?;
    Ok(applied)
}

pub fn exchange_changes(
    conn: &mut Connection,
    incoming: &[SyncRecord],
    since_revision: i64,
) -> AppResult<(i64, Vec<SyncRecord>)> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    merge(&tx, incoming, now_ms())?;
    let revision = current_revision(&tx)?;
    let changes = export_changes_since(&tx, since_revision)?;
    tx.commit()?;
    Ok((revision, changes))
}

pub(crate) fn peer_cursors(conn: &Connection, token_hash: &str) -> AppResult<(i64, i64)> {
    Ok(conn
        .query_row(
            "SELECT sent_revision, received_revision FROM sync_cursors WHERE token_hash = ?1",
            [token_hash],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or_default())
}

pub(crate) fn accept_response(
    conn: &mut Connection,
    token_hash: &str,
    sent_revision: i64,
    received_revision: i64,
    incoming: &[SyncRecord],
) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let latest = incoming.iter().map(|record| record.updated_at).max().unwrap_or(0);
    merge(&tx, incoming, now_ms().max(latest.saturating_add(1)))?;
    tx.execute(
        "INSERT OR REPLACE INTO sync_cursors (id, token_hash, sent_revision, received_revision)
         VALUES (1, ?1, ?2, ?3)",
        params![token_hash, sent_revision, received_revision],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SyncRecord, incoming_wins};

    fn record(payload: Option<&str>, updated_at: i64, deleted_at: Option<i64>) -> SyncRecord {
        SyncRecord {
            entity_type: "library_entry".into(),
            entity_key: "alice|tt0133093".into(),
            payload_json: payload.map(str::to_owned),
            updated_at,
            deleted_at,
        }
    }

    #[test]
    fn incoming_wins_resolves_timestamps_tombstones_and_ties() {
        assert!(incoming_wins(None, &record(Some("a"), 10, None)));

        let local_live = (Some("b".to_owned()), 100, None);
        assert!(incoming_wins(Some(&local_live), &record(Some("a"), 101, None)));
        assert!(!incoming_wins(Some(&local_live), &record(Some("z"), 99, None)));
        assert!(!incoming_wins(Some(&local_live), &record(None, 100, Some(100))));
        assert!(incoming_wins(Some(&local_live), &record(Some("c"), 100, None)));
        assert!(!incoming_wins(Some(&local_live), &record(Some("a"), 100, None)));

        let local_deleted = (None, 100, Some(100));
        assert!(incoming_wins(Some(&local_deleted), &record(Some("a"), 100, None)));
    }
}
