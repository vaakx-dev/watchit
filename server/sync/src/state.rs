use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult};

use crate::clock::now_ms;

const ENTITY_PROFILE: &str = "profile";
const ENTITY_LIBRARY_ENTRY: &str = "library_entry";
const ENTITY_WATCH_PROGRESS: &str = "watch_progress";
const ENTITY_SEASON_RATING: &str = "season_rating";
const ENTITY_RANKING_SYSTEM: &str = "ranking_system";
const ENTITY_DUEL_RESULT: &str = "duel_result";
const ENTITY_DUEL_SKIP: &str = "duel_skip";
const ENTITY_SHOW_PREFS: &str = "show_preferences";
const ENTITY_FOLLOWED_SHOW: &str = "followed_show";
const ENTITY_TORRENT_QUALITY: &str = "torrent_quality";
const ENTITY_TORRENT_SETTINGS: &str = "torrent_settings";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRecord {
    pub entity_type: String,
    pub entity_key: String,
    pub payload_json: Option<String>,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProfilePayload {
    name: String,
    created_at: String,
    is_admin: bool,
    avatar_seed: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LibraryEntryPayload {
    profile: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct WatchProgressPayload {
    profile: String,
    id: String,
    position_seconds: f64,
    duration_seconds: f64,
    updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SeasonRatingPayload {
    profile: String,
    series_id: String,
    season: i64,
    rating: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RankingSystemPayload {
    profile: String,
    system: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DuelResultPayload {
    profile: String,
    first: String,
    second: String,
    score: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DuelSkipPayload {
    profile: String,
    first: String,
    second: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ShowPrefsPayload {
    profile: String,
    series_id: String,
    audio_lang: Option<String>,
    subtitle_lang: Option<String>,
    subtitle_offset_ms: i64,
    playback_rate: f64,
    preferred_group: Option<String>,
    updated_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FollowedShowPayload {
    series_id: String,
    ahead_count: i64,
    quality_profile: Option<String>,
    created_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TorrentQualityPayload {
    profile: String,
    value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TorrentSettingsPayload {
    value: serde_json::Value,
}

fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let exists: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

fn profile_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn to_json<T: Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value).map_err(AppError::internal)
}

fn profile_names_by_id(conn: &Connection) -> AppResult<HashMap<i64, String>> {
    if !table_exists(conn, "profiles")? {
        return Ok(HashMap::new());
    }
    let mut statement = conn.prepare("SELECT id, name FROM profiles")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, name) = row?;
        map.insert(id, name);
    }
    Ok(map)
}

fn resolve_profile_id(conn: &Connection, profile_name: &str) -> AppResult<Option<i64>> {
    if !table_exists(conn, "profiles")? {
        return Ok(None);
    }
    conn.query_row(
        "SELECT id FROM profiles WHERE lower(name) = lower(?1)",
        [profile_name],
        |row| row.get(0),
    )
    .optional()
    .map_err(AppError::from)
}

fn collect_live_entities(conn: &Connection) -> AppResult<BTreeMap<(String, String), String>> {
    let mut live = BTreeMap::new();
    let profiles = profile_names_by_id(conn)?;

    if table_exists(conn, "profiles")? {
        let mut statement = conn.prepare("SELECT name, created_at, is_admin, avatar_seed FROM profiles")?;
        let rows = statement.query_map([], |row| {
            Ok(ProfilePayload {
                name: row.get(0)?,
                created_at: row.get(1)?,
                is_admin: row.get::<_, i64>(2)? != 0,
                avatar_seed: row.get(3)?,
            })
        })?;
        for row in rows {
            let payload = row?;
            let key = profile_key(&payload.name);
            live.insert((ENTITY_PROFILE.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "library_entries")? {
        let mut statement = conn.prepare(
            "SELECT profile_id, id, series_id, rating, status, favorite, recommended, saved, opened_at, position
             FROM library_entries",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<f64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, i64>(5)? != 0,
                row.get::<_, i64>(6)? != 0,
                row.get::<_, i64>(7)? != 0,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
            ))
        })?;
        for row in rows {
            let (profile_id, id, series_id, rating, status, favorite, recommended, saved, opened_at, position) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}", profile_key(profile_name), id);
            let payload = LibraryEntryPayload {
                profile: profile_name.clone(),
                id,
                series_id,
                rating,
                status,
                favorite,
                recommended,
                saved,
                opened_at,
                position,
            };
            live.insert((ENTITY_LIBRARY_ENTRY.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "watch_progress")? {
        let mut statement = conn.prepare(
            "SELECT profile_id, id, position_seconds, duration_seconds, updated_at FROM watch_progress",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (profile_id, id, position_seconds, duration_seconds, updated_at) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}", profile_key(profile_name), id);
            let payload = WatchProgressPayload {
                profile: profile_name.clone(),
                id,
                position_seconds,
                duration_seconds,
                updated_at,
            };
            live.insert((ENTITY_WATCH_PROGRESS.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "season_ratings")? {
        let mut statement = conn.prepare("SELECT profile_id, series_id, season, rating FROM season_ratings")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })?;
        for row in rows {
            let (profile_id, series_id, season, rating) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}|{}", profile_key(profile_name), series_id, season);
            let payload = SeasonRatingPayload {
                profile: profile_name.clone(),
                series_id,
                season,
                rating,
            };
            live.insert((ENTITY_SEASON_RATING.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "ranking_systems")? {
        let mut statement = conn.prepare("SELECT profile_id, system FROM ranking_systems")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
        for row in rows {
            let (profile_id, system) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = profile_key(profile_name);
            let payload = RankingSystemPayload {
                profile: profile_name.clone(),
                system,
            };
            live.insert((ENTITY_RANKING_SYSTEM.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "duel_results")? {
        let mut statement = conn.prepare("SELECT profile_id, first, second, score FROM duel_results ORDER BY id ASC")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })?;
        for row in rows {
            let (profile_id, first, second, score) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}|{}", profile_key(profile_name), first, second);
            let payload = DuelResultPayload {
                profile: profile_name.clone(),
                first,
                second,
                score,
            };
            live.insert((ENTITY_DUEL_RESULT.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "duel_skips")? {
        let mut statement = conn.prepare("SELECT profile_id, first, second FROM duel_skips")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (profile_id, first, second) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}|{}", profile_key(profile_name), first, second);
            let payload = DuelSkipPayload {
                profile: profile_name.clone(),
                first,
                second,
            };
            live.insert((ENTITY_DUEL_SKIP.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "show_preferences")? {
        let mut statement = conn.prepare(
            "SELECT profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at
             FROM show_preferences",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })?;
        for row in rows {
            let (profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = format!("{}|{}", profile_key(profile_name), series_id);
            let payload = ShowPrefsPayload {
                profile: profile_name.clone(),
                series_id,
                audio_lang,
                subtitle_lang,
                subtitle_offset_ms,
                playback_rate,
                preferred_group,
                updated_at,
            };
            live.insert((ENTITY_SHOW_PREFS.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "followed_shows")? {
        let mut statement = conn.prepare(
            "SELECT series_id, ahead_count, quality_profile, created_at FROM followed_shows",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(FollowedShowPayload {
                series_id: row.get(0)?,
                ahead_count: row.get(1)?,
                quality_profile: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        for row in rows {
            let payload = row?;
            live.insert(
                (ENTITY_FOLLOWED_SHOW.to_owned(), payload.series_id.clone()),
                to_json(&payload)?,
            );
        }
    }

    if table_exists(conn, "torrent_quality")? {
        let mut statement = conn.prepare("SELECT profile_id, value FROM torrent_quality")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
        for row in rows {
            let (profile_id, value) = row?;
            let Some(profile_name) = profiles.get(&profile_id) else {
                continue;
            };
            let key = profile_key(profile_name);
            let payload = TorrentQualityPayload {
                profile: profile_name.clone(),
                value,
            };
            live.insert((ENTITY_TORRENT_QUALITY.to_owned(), key), to_json(&payload)?);
        }
    }

    if table_exists(conn, "torrent_settings")? {
        let raw: Option<String> = conn
            .query_row("SELECT value FROM torrent_settings WHERE id = 1", [], |row| row.get(0))
            .optional()?;
        if let Some(raw) = raw
            && let Ok(mut parsed) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            if let Some(object) = parsed.as_object_mut() {
                object.remove("download_dir");
            }
            let payload = TorrentSettingsPayload { value: parsed };
            live.insert(
                (ENTITY_TORRENT_SETTINGS.to_owned(), "default".to_owned()),
                to_json(&payload)?,
            );
        }
    }

    Ok(live)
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
    for ((entity_type, entity_key), payload_json) in &live {
        let unchanged = tracked
            .get(&(entity_type.clone(), entity_key.clone()))
            .is_some_and(|(stored, _, deleted_at)| deleted_at.is_none() && stored.as_deref() == Some(payload_json.as_str()));
        if !unchanged {
            upsert.execute(params![entity_type, entity_key, payload_json, version, revision])?;
        }
    }
    drop(upsert);

    let mut tombstone = tx.prepare(
        "UPDATE sync_state SET payload_json = NULL, updated_at = ?1, deleted_at = ?1, revision = ?4
         WHERE entity_type = ?2 AND entity_key = ?3",
    )?;
    for ((entity_type, entity_key), (_, _, deleted_at)) in &tracked {
        if deleted_at.is_none() && !live.contains_key(&(entity_type.clone(), entity_key.clone())) {
            tombstone.execute(params![version, entity_type, entity_key, revision])?;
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

fn apply_entity_mutation(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    let deleted = record.deleted_at.is_some();
    match record.entity_type.as_str() {
        ENTITY_PROFILE => {
            if !table_exists(conn, "profiles")? {
                return Ok(());
            }
            if deleted {
                let admin_count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM profiles WHERE is_admin = 1",
                    [],
                    |row| row.get(0),
                )?;
                let target_admin: Option<i64> = conn
                    .query_row(
                        "SELECT is_admin FROM profiles WHERE lower(name) = lower(?1)",
                        [&record.entity_key],
                        |row| row.get(0),
                    )
                    .optional()?;
                if target_admin == Some(1) && admin_count <= 1 {
                    return Ok(());
                }
                conn.execute("DELETE FROM profiles WHERE lower(name) = lower(?1)", [&record.entity_key])?;
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: ProfilePayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let existing = resolve_profile_id(conn, &payload.name)?;
            match existing {
                Some(id) => {
                    conn.execute(
                        "UPDATE profiles SET name = ?1, is_admin = ?2, avatar_seed = ?3 WHERE id = ?4",
                        params![payload.name, if payload.is_admin { 1i64 } else { 0i64 }, payload.avatar_seed, id],
                    )?;
                }
                None => {
                    conn.execute(
                        "INSERT INTO profiles (name, created_at, is_admin, avatar_seed) VALUES (?1, ?2, ?3, ?4)",
                        params![payload.name, payload.created_at, if payload.is_admin { 1i64 } else { 0i64 }, payload.avatar_seed],
                    )?;
                }
            }
        }
        ENTITY_LIBRARY_ENTRY => {
            if !table_exists(conn, "library_entries")? {
                return Ok(());
            }
            if deleted {
                if let Some((profile_name, title_id)) = record.entity_key.split_once('|')
                    && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
                {
                    conn.execute(
                        "DELETE FROM library_entries WHERE profile_id = ?1 AND id = ?2",
                        params![profile_id, title_id],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: LibraryEntryPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO library_entries (profile_id, id, series_id, rating, status, favorite, recommended, saved, opened_at, position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT(profile_id, id) DO UPDATE SET
                   series_id = excluded.series_id,
                   rating = excluded.rating,
                   status = excluded.status,
                   favorite = excluded.favorite,
                   recommended = excluded.recommended,
                   saved = excluded.saved,
                   opened_at = excluded.opened_at,
                   position = excluded.position",
                params![
                    profile_id,
                    payload.id,
                    payload.series_id,
                    payload.rating,
                    payload.status,
                    if payload.favorite { 1i64 } else { 0i64 },
                    if payload.recommended { 1i64 } else { 0i64 },
                    if payload.saved { 1i64 } else { 0i64 },
                    payload.opened_at,
                    payload.position,
                ],
            )?;
        }
        ENTITY_WATCH_PROGRESS => {
            if !table_exists(conn, "watch_progress")? {
                return Ok(());
            }
            if deleted {
                if let Some((profile_name, title_id)) = record.entity_key.split_once('|')
                    && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
                {
                    conn.execute(
                        "DELETE FROM watch_progress WHERE profile_id = ?1 AND id = ?2",
                        params![profile_id, title_id],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: WatchProgressPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(profile_id, id) DO UPDATE SET
                   position_seconds = excluded.position_seconds,
                   duration_seconds = excluded.duration_seconds,
                   updated_at = excluded.updated_at",
                params![
                    profile_id,
                    payload.id,
                    payload.position_seconds,
                    payload.duration_seconds,
                    payload.updated_at,
                ],
            )?;
        }
        ENTITY_SEASON_RATING => {
            if !table_exists(conn, "season_ratings")? {
                return Ok(());
            }
            if deleted {
                let mut parts = record.entity_key.splitn(3, '|');
                if let (Some(profile_name), Some(series_id), Some(season_raw)) = (parts.next(), parts.next(), parts.next())
                    && let (Some(profile_id), Ok(season)) = (resolve_profile_id(conn, profile_name)?, season_raw.parse::<i64>())
                {
                    conn.execute(
                        "DELETE FROM season_ratings WHERE profile_id = ?1 AND series_id = ?2 AND season = ?3",
                        params![profile_id, series_id, season],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: SeasonRatingPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO season_ratings (profile_id, series_id, season, rating) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(profile_id, series_id, season) DO UPDATE SET rating = excluded.rating",
                params![profile_id, payload.series_id, payload.season, payload.rating],
            )?;
        }
        ENTITY_RANKING_SYSTEM => {
            if !table_exists(conn, "ranking_systems")? {
                return Ok(());
            }
            if deleted {
                if let Some(profile_id) = resolve_profile_id(conn, &record.entity_key)? {
                    conn.execute("DELETE FROM ranking_systems WHERE profile_id = ?1", [profile_id])?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: RankingSystemPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO ranking_systems (profile_id, system) VALUES (?1, ?2)
                 ON CONFLICT(profile_id) DO UPDATE SET system = excluded.system",
                params![profile_id, payload.system],
            )?;
        }
        ENTITY_DUEL_RESULT => {
            if !table_exists(conn, "duel_results")? {
                return Ok(());
            }
            if deleted {
                let mut parts = record.entity_key.splitn(3, '|');
                if let (Some(profile_name), Some(first), Some(second)) = (parts.next(), parts.next(), parts.next())
                    && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
                {
                    conn.execute(
                        "DELETE FROM duel_results WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
                        params![profile_id, first, second],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: DuelResultPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "DELETE FROM duel_results WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
                params![profile_id, payload.first, payload.second],
            )?;
            conn.execute(
                "INSERT INTO duel_results (profile_id, first, second, score) VALUES (?1, ?2, ?3, ?4)",
                params![profile_id, payload.first, payload.second, payload.score],
            )?;
        }
        ENTITY_DUEL_SKIP => {
            if !table_exists(conn, "duel_skips")? {
                return Ok(());
            }
            if deleted {
                let mut parts = record.entity_key.splitn(3, '|');
                if let (Some(profile_name), Some(first), Some(second)) = (parts.next(), parts.next(), parts.next())
                    && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
                {
                    conn.execute(
                        "DELETE FROM duel_skips WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
                        params![profile_id, first, second],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: DuelSkipPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT OR IGNORE INTO duel_skips (profile_id, first, second) VALUES (?1, ?2, ?3)",
                params![profile_id, payload.first, payload.second],
            )?;
        }
        ENTITY_SHOW_PREFS => {
            if !table_exists(conn, "show_preferences")? {
                return Ok(());
            }
            if deleted {
                if let Some((profile_name, series_id)) = record.entity_key.split_once('|')
                    && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
                {
                    conn.execute(
                        "DELETE FROM show_preferences WHERE profile_id = ?1 AND series_id = ?2",
                        params![profile_id, series_id],
                    )?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: ShowPrefsPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO show_preferences (profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, preferred_group, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(profile_id, series_id) DO UPDATE SET
                   audio_lang = excluded.audio_lang,
                   subtitle_lang = excluded.subtitle_lang,
                   subtitle_offset_ms = excluded.subtitle_offset_ms,
                   playback_rate = excluded.playback_rate,
                   preferred_group = excluded.preferred_group,
                   updated_at = excluded.updated_at",
                params![
                    profile_id,
                    payload.series_id,
                    payload.audio_lang,
                    payload.subtitle_lang,
                    payload.subtitle_offset_ms,
                    payload.playback_rate,
                    payload.preferred_group,
                    payload.updated_at,
                ],
            )?;
        }
        ENTITY_FOLLOWED_SHOW => {
            if !table_exists(conn, "followed_shows")? {
                return Ok(());
            }
            if deleted {
                conn.execute("DELETE FROM followed_shows WHERE series_id = ?1", [&record.entity_key])?;
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: FollowedShowPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            conn.execute(
                "INSERT INTO followed_shows (series_id, ahead_count, quality_profile, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(series_id) DO UPDATE SET
                   ahead_count = excluded.ahead_count,
                   quality_profile = excluded.quality_profile,
                   created_at = excluded.created_at",
                params![
                    payload.series_id,
                    payload.ahead_count,
                    payload.quality_profile,
                    payload.created_at,
                ],
            )?;
        }
        ENTITY_TORRENT_QUALITY => {
            if !table_exists(conn, "torrent_quality")? {
                return Ok(());
            }
            if deleted {
                if let Some(profile_id) = resolve_profile_id(conn, &record.entity_key)? {
                    conn.execute("DELETE FROM torrent_quality WHERE profile_id = ?1", [profile_id])?;
                }
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: TorrentQualityPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
                return Ok(());
            };
            conn.execute(
                "INSERT INTO torrent_quality (profile_id, value) VALUES (?1, ?2)
                 ON CONFLICT(profile_id) DO UPDATE SET value = excluded.value",
                params![profile_id, payload.value],
            )?;
        }
        ENTITY_TORRENT_SETTINGS => {
            if !table_exists(conn, "torrent_settings")? || deleted {
                return Ok(());
            }
            let Some(raw) = &record.payload_json else {
                return Ok(());
            };
            let payload: TorrentSettingsPayload = serde_json::from_str(raw).map_err(AppError::internal)?;
            let existing: Option<String> = conn
                .query_row("SELECT value FROM torrent_settings WHERE id = 1", [], |row| row.get(0))
                .optional()?;
            let mut merged = payload.value;
            if let (Some(existing), Some(target)) = (existing, merged.as_object_mut())
                && let Ok(local_value) = serde_json::from_str::<serde_json::Value>(&existing)
                && let Some(download_dir) = local_value.get("download_dir").cloned()
            {
                target.insert("download_dir".to_owned(), download_dir);
            }
            if merged.get("download_dir").is_some() {
                let text = serde_json::to_string(&merged).map_err(AppError::internal)?;
                conn.execute(
                    "INSERT INTO torrent_settings (id, value) VALUES (1, ?1)
                     ON CONFLICT(id) DO UPDATE SET value = excluded.value",
                    [text],
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn apply_incoming(tx: &Connection, incoming: &[SyncRecord], revision: i64) -> AppResult<usize> {
    if incoming.is_empty() {
        return Ok(0);
    }

    let mut ordered: Vec<&SyncRecord> = incoming.iter().collect();
    ordered.sort_by_key(|record| if record.entity_type == ENTITY_PROFILE { 0u8 } else { 1u8 });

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
        apply_entity_mutation(tx, record)?;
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
