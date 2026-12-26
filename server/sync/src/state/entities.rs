use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult, Region};

use super::SyncRecord;
use crate::store::table_exists;

pub(super) const ENTITY_PROFILE: &str = "profile";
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

pub(super) type LiveEntities = BTreeMap<(String, String), String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProfilePayload {
    name: String,
    created_at: String,
    is_admin: bool,
    avatar_seed: i64,
    #[serde(default)]
    region: Option<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scores: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    score: Option<f64>,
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

fn profile_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn insert_live(live: &mut LiveEntities, entity_type: &str, key: String, payload: &impl Serialize) -> AppResult<()> {
    let json = serde_json::to_string(payload).map_err(AppError::internal)?;
    live.insert((entity_type.to_owned(), key), json);
    Ok(())
}

fn decode_payload<T: DeserializeOwned>(record: &SyncRecord) -> AppResult<Option<T>> {
    let Some(raw) = &record.payload_json else {
        return Ok(None);
    };
    serde_json::from_str(raw)
        .map(Some)
        .map_err(|error| AppError::bad_request(format!("Invalid sync payload: {error}")))
}

fn is_valid_rating(rating: f64) -> bool {
    let halves = rating * 2.0;
    rating.is_finite() && halves.fract() == 0.0 && (1.0..=10.0).contains(&halves)
}

fn is_valid_status(status: &str) -> bool {
    matches!(status, "want" | "watching" | "paused" | "watched" | "dropped")
}

fn is_valid_ranking_system(system: &str) -> bool {
    matches!(system, "stars" | "duels")
}

fn is_valid_duel_score(score: f64) -> bool {
    score == 0.5 || score == 1.0
}

fn duel_scores(payload: &DuelResultPayload) -> AppResult<Vec<f64>> {
    let scores = if !payload.scores.is_empty() {
        payload.scores.clone()
    } else if let Some(score) = payload.score {
        vec![score]
    } else {
        return Err(AppError::bad_request("Duel result payload is missing scores."));
    };
    if !scores.iter().all(|&score| is_valid_duel_score(score)) {
        return Err(AppError::bad_request("Duel score must be 0.5 or 1.0."));
    }
    Ok(scores)
}

pub(super) fn validate_record(record: &SyncRecord) -> AppResult<()> {
    let known = matches!(
        record.entity_type.as_str(),
        ENTITY_PROFILE
            | ENTITY_LIBRARY_ENTRY
            | ENTITY_WATCH_PROGRESS
            | ENTITY_SEASON_RATING
            | ENTITY_RANKING_SYSTEM
            | ENTITY_DUEL_RESULT
            | ENTITY_DUEL_SKIP
            | ENTITY_SHOW_PREFS
            | ENTITY_FOLLOWED_SHOW
            | ENTITY_TORRENT_QUALITY
            | ENTITY_TORRENT_SETTINGS
    );
    if !known {
        return Err(AppError::bad_request(format!(
            "Unknown sync entity type: {}",
            record.entity_type
        )));
    }
    if record.deleted_at.is_some() {
        return Ok(());
    }
    if record.payload_json.is_none() {
        return Err(AppError::bad_request("Sync record is missing payload_json."));
    }
    match record.entity_type.as_str() {
        ENTITY_PROFILE => {
            let payload = decode_payload::<ProfilePayload>(record)?.unwrap();
            let trimmed = payload.name.trim();
            let len = trimmed.chars().count();
            if !(1..=24).contains(&len) || trimmed.chars().any(char::is_control) {
                return Err(AppError::bad_request("Invalid profile name in sync payload."));
            }
            if let Some(region) = &payload.region
                && Region::parse(region).is_none()
            {
                return Err(AppError::bad_request("Invalid profile region in sync payload."));
            }
        }
        ENTITY_LIBRARY_ENTRY => {
            let payload = decode_payload::<LibraryEntryPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() || payload.id.trim().is_empty() {
                return Err(AppError::bad_request("Library entry requires profile and id."));
            }
            if let Some(rating) = payload.rating
                && !is_valid_rating(rating)
            {
                return Err(AppError::bad_request("Library rating must be 0.5 to 5 in half-star steps."));
            }
            if let Some(status) = &payload.status
                && !is_valid_status(status)
            {
                return Err(AppError::bad_request("Invalid library status in sync payload."));
            }
        }
        ENTITY_WATCH_PROGRESS => {
            let payload = decode_payload::<WatchProgressPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() || payload.id.trim().is_empty() {
                return Err(AppError::bad_request("Watch progress requires profile and id."));
            }
            if !payload.position_seconds.is_finite() || payload.position_seconds < 0.0 {
                return Err(AppError::bad_request("Watch progress position_seconds must be non-negative."));
            }
            if !payload.duration_seconds.is_finite() || payload.duration_seconds <= 0.0 {
                return Err(AppError::bad_request("Watch progress duration_seconds must be positive."));
            }
        }
        ENTITY_SEASON_RATING => {
            let payload = decode_payload::<SeasonRatingPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() || payload.series_id.trim().is_empty() {
                return Err(AppError::bad_request("Season rating requires profile and series_id."));
            }
            if !(0..=99_999).contains(&payload.season) {
                return Err(AppError::bad_request("Season number out of range in sync payload."));
            }
            if !is_valid_rating(payload.rating) {
                return Err(AppError::bad_request("Season rating must be 0.5 to 5 in half-star steps."));
            }
        }
        ENTITY_RANKING_SYSTEM => {
            let payload = decode_payload::<RankingSystemPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() {
                return Err(AppError::bad_request("Ranking system requires profile."));
            }
            if !is_valid_ranking_system(&payload.system) {
                return Err(AppError::bad_request("Ranking system must be stars or duels."));
            }
        }
        ENTITY_DUEL_RESULT => {
            let payload = decode_payload::<DuelResultPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty()
                || payload.first.trim().is_empty()
                || payload.second.trim().is_empty()
                || payload.first == payload.second
            {
                return Err(AppError::bad_request("Invalid duel contenders in sync payload."));
            }
            let _ = duel_scores(&payload)?;
        }
        ENTITY_DUEL_SKIP => {
            let payload = decode_payload::<DuelSkipPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty()
                || payload.first.trim().is_empty()
                || payload.second.trim().is_empty()
                || payload.first == payload.second
            {
                return Err(AppError::bad_request("Invalid duel skip in sync payload."));
            }
        }
        ENTITY_SHOW_PREFS => {
            let payload = decode_payload::<ShowPrefsPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() || payload.series_id.trim().is_empty() {
                return Err(AppError::bad_request("Show preferences require profile and series_id."));
            }
            if !payload.playback_rate.is_finite() || !(0.5..=2.5).contains(&payload.playback_rate) {
                return Err(AppError::bad_request("Show preferences playback_rate must be between 0.5 and 2.5."));
            }
            if !(-10_000..=10_000).contains(&payload.subtitle_offset_ms) {
                return Err(AppError::bad_request("Show preferences subtitle_offset_ms must be between -10000 and 10000."));
            }
        }
        ENTITY_FOLLOWED_SHOW => {
            let payload = decode_payload::<FollowedShowPayload>(record)?.unwrap();
            if payload.series_id.trim().is_empty() || payload.ahead_count < 0 {
                return Err(AppError::bad_request("Invalid followed show in sync payload."));
            }
        }
        ENTITY_TORRENT_QUALITY => {
            let payload = decode_payload::<TorrentQualityPayload>(record)?.unwrap();
            if payload.profile.trim().is_empty() || payload.value.trim().is_empty() {
                return Err(AppError::bad_request("Invalid torrent quality in sync payload."));
            }
        }
        ENTITY_TORRENT_SETTINGS => {
            let payload = decode_payload::<TorrentSettingsPayload>(record)?.unwrap();
            if !payload.value.is_object() {
                return Err(AppError::bad_request("Torrent settings payload must be a JSON object."));
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn split_key_3(key: &str) -> Option<(&str, &str, &str)> {
    let mut parts = key.splitn(3, '|');
    Some((parts.next()?, parts.next()?, parts.next()?))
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

fn has_profile_region_column(conn: &Connection) -> AppResult<bool> {
    let mut statement = conn.prepare("PRAGMA table_info(profiles)")?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(columns.iter().any(|column| column == "region"))
}

fn collect_profiles(conn: &Connection, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "profiles")? {
        return Ok(());
    }
    let has_region = has_profile_region_column(conn)?;
    let sql = if has_region {
        "SELECT name, created_at, is_admin, avatar_seed, region FROM profiles"
    } else {
        "SELECT name, created_at, is_admin, avatar_seed, NULL FROM profiles"
    };
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map([], |row| {
        Ok(ProfilePayload {
            name: row.get(0)?,
            created_at: row.get(1)?,
            is_admin: row.get::<_, i64>(2)? != 0,
            avatar_seed: row.get(3)?,
            region: row.get(4)?,
        })
    })?;
    for row in rows {
        let payload = row?;
        let key = profile_key(&payload.name);
        insert_live(live, ENTITY_PROFILE, key, &payload)?;
    }
    Ok(())
}

fn collect_library_entries(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "library_entries")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_LIBRARY_ENTRY, key, &payload)?;
    }
    Ok(())
}

fn collect_watch_progress(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "watch_progress")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_WATCH_PROGRESS, key, &payload)?;
    }
    Ok(())
}

fn collect_season_ratings(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "season_ratings")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_SEASON_RATING, key, &payload)?;
    }
    Ok(())
}

fn collect_ranking_systems(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "ranking_systems")? {
        return Ok(());
    }
    let mut statement = conn.prepare("SELECT profile_id, system FROM ranking_systems")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (profile_id, system) = row?;
        let Some(profile_name) = profiles.get(&profile_id) else {
            continue;
        };
        let payload = RankingSystemPayload {
            profile: profile_name.clone(),
            system,
        };
        insert_live(live, ENTITY_RANKING_SYSTEM, profile_key(profile_name), &payload)?;
    }
    Ok(())
}

fn collect_duel_results(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "duel_results")? {
        return Ok(());
    }
    let mut statement = conn.prepare("SELECT profile_id, first, second, score FROM duel_results ORDER BY id ASC")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, f64>(3)?,
        ))
    })?;
    let mut grouped: BTreeMap<(String, String, String), (String, Vec<f64>)> = BTreeMap::new();
    for row in rows {
        let (profile_id, first, second, score) = row?;
        let Some(profile_name) = profiles.get(&profile_id) else {
            continue;
        };
        let key = (profile_key(profile_name), first, second);
        grouped
            .entry(key)
            .or_insert_with(|| (profile_name.clone(), Vec::new()))
            .1
            .push(score);
    }
    for ((profile_k, first, second), (profile, scores)) in grouped {
        let key = format!("{profile_k}|{first}|{second}");
        let payload = DuelResultPayload {
            profile,
            first,
            second,
            scores,
            score: None,
        };
        insert_live(live, ENTITY_DUEL_RESULT, key, &payload)?;
    }
    Ok(())
}

fn collect_duel_skips(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "duel_skips")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_DUEL_SKIP, key, &payload)?;
    }
    Ok(())
}

fn collect_show_prefs(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "show_preferences")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_SHOW_PREFS, key, &payload)?;
    }
    Ok(())
}

fn collect_followed_shows(conn: &Connection, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "followed_shows")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_FOLLOWED_SHOW, payload.series_id.clone(), &payload)?;
    }
    Ok(())
}

fn collect_torrent_quality(conn: &Connection, profiles: &HashMap<i64, String>, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "torrent_quality")? {
        return Ok(());
    }
    let mut statement = conn.prepare("SELECT profile_id, value FROM torrent_quality")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (profile_id, value) = row?;
        let Some(profile_name) = profiles.get(&profile_id) else {
            continue;
        };
        let payload = TorrentQualityPayload {
            profile: profile_name.clone(),
            value,
        };
        insert_live(live, ENTITY_TORRENT_QUALITY, profile_key(profile_name), &payload)?;
    }
    Ok(())
}

fn collect_torrent_settings(conn: &Connection, live: &mut LiveEntities) -> AppResult<()> {
    if !table_exists(conn, "torrent_settings")? {
        return Ok(());
    }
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
        insert_live(live, ENTITY_TORRENT_SETTINGS, "default".to_owned(), &payload)?;
    }
    Ok(())
}

pub(super) fn collect_live_entities(conn: &Connection) -> AppResult<LiveEntities> {
    let mut live = BTreeMap::new();
    let profiles = profile_names_by_id(conn)?;
    collect_profiles(conn, &mut live)?;
    collect_library_entries(conn, &profiles, &mut live)?;
    collect_watch_progress(conn, &profiles, &mut live)?;
    collect_season_ratings(conn, &profiles, &mut live)?;
    collect_ranking_systems(conn, &profiles, &mut live)?;
    collect_duel_results(conn, &profiles, &mut live)?;
    collect_duel_skips(conn, &profiles, &mut live)?;
    collect_show_prefs(conn, &profiles, &mut live)?;
    collect_followed_shows(conn, &mut live)?;
    collect_torrent_quality(conn, &profiles, &mut live)?;
    collect_torrent_settings(conn, &mut live)?;
    Ok(live)
}

fn is_last_admin(conn: &Connection, id: i64) -> AppResult<bool> {
    let target_admin: Option<i64> = conn
        .query_row("SELECT is_admin FROM profiles WHERE id = ?1", [id], |row| row.get(0))
        .optional()?;
    if target_admin != Some(1) {
        return Ok(false);
    }
    let admin_count: i64 = conn.query_row("SELECT COUNT(*) FROM profiles WHERE is_admin = 1", [], |row| row.get(0))?;
    Ok(admin_count <= 1)
}

fn find_renamed_profile_id(
    conn: &Connection,
    created_at: &str,
    tombstoned_profiles: &HashSet<String>,
) -> AppResult<Option<i64>> {
    if tombstoned_profiles.is_empty() {
        return Ok(None);
    }
    let mut statement = conn.prepare("SELECT id, name FROM profiles WHERE created_at = ?1")?;
    let matches: Vec<i64> = statement
        .query_map([created_at], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, name)| tombstoned_profiles.contains(&profile_key(name)))
        .map(|(id, _)| id)
        .collect();
    Ok(if matches.len() == 1 { Some(matches[0]) } else { None })
}

fn apply_profile(
    conn: &Connection,
    record: &SyncRecord,
    tombstoned_profiles: &HashSet<String>,
) -> AppResult<()> {
    if !table_exists(conn, "profiles")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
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
    let Some(payload) = decode_payload::<ProfilePayload>(record)? else {
        return Ok(());
    };
    let has_region = has_profile_region_column(conn)?;
    let existing_id = match resolve_profile_id(conn, &payload.name)? {
        Some(id) => Some(id),
        None => find_renamed_profile_id(conn, &payload.created_at, tombstoned_profiles)?,
    };
    match existing_id {
        Some(id) => {
            let effective_admin = if !payload.is_admin && is_last_admin(conn, id)? {
                true
            } else {
                payload.is_admin
            };
            if has_region {
                conn.execute(
                    "UPDATE profiles SET name = ?1, is_admin = ?2, avatar_seed = ?3, region = ?4 WHERE id = ?5",
                    params![payload.name, i64::from(effective_admin), payload.avatar_seed, payload.region, id],
                )?;
            } else {
                conn.execute(
                    "UPDATE profiles SET name = ?1, is_admin = ?2, avatar_seed = ?3 WHERE id = ?4",
                    params![payload.name, i64::from(effective_admin), payload.avatar_seed, id],
                )?;
            }
        }
        None if has_region => {
            conn.execute(
                "INSERT INTO profiles (name, created_at, is_admin, avatar_seed, region) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![payload.name, payload.created_at, i64::from(payload.is_admin), payload.avatar_seed, payload.region],
            )?;
        }
        None => {
            conn.execute(
                "INSERT INTO profiles (name, created_at, is_admin, avatar_seed) VALUES (?1, ?2, ?3, ?4)",
                params![payload.name, payload.created_at, i64::from(payload.is_admin), payload.avatar_seed],
            )?;
        }
    }
    Ok(())
}

fn apply_library_entry(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "library_entries")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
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
    let Some(payload) = decode_payload::<LibraryEntryPayload>(record)? else {
        return Ok(());
    };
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
            i64::from(payload.favorite),
            i64::from(payload.recommended),
            i64::from(payload.saved),
            payload.opened_at,
            payload.position,
        ],
    )?;
    Ok(())
}

fn apply_watch_progress(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "watch_progress")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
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
    let Some(payload) = decode_payload::<WatchProgressPayload>(record)? else {
        return Ok(());
    };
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
    Ok(())
}

fn apply_season_rating(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "season_ratings")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        if let Some((profile_name, series_id, season_raw)) = split_key_3(&record.entity_key)
            && let (Some(profile_id), Ok(season)) = (resolve_profile_id(conn, profile_name)?, season_raw.parse::<i64>())
        {
            conn.execute(
                "DELETE FROM season_ratings WHERE profile_id = ?1 AND series_id = ?2 AND season = ?3",
                params![profile_id, series_id, season],
            )?;
        }
        return Ok(());
    }
    let Some(payload) = decode_payload::<SeasonRatingPayload>(record)? else {
        return Ok(());
    };
    let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO season_ratings (profile_id, series_id, season, rating) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(profile_id, series_id, season) DO UPDATE SET rating = excluded.rating",
        params![profile_id, payload.series_id, payload.season, payload.rating],
    )?;
    Ok(())
}

fn apply_ranking_system(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "ranking_systems")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        if let Some(profile_id) = resolve_profile_id(conn, &record.entity_key)? {
            conn.execute("DELETE FROM ranking_systems WHERE profile_id = ?1", [profile_id])?;
        }
        return Ok(());
    }
    let Some(payload) = decode_payload::<RankingSystemPayload>(record)? else {
        return Ok(());
    };
    let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO ranking_systems (profile_id, system) VALUES (?1, ?2)
         ON CONFLICT(profile_id) DO UPDATE SET system = excluded.system",
        params![profile_id, payload.system],
    )?;
    Ok(())
}

fn apply_duel_result(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "duel_results")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        if let Some((profile_name, first, second)) = split_key_3(&record.entity_key)
            && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
        {
            conn.execute(
                "DELETE FROM duel_results WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
                params![profile_id, first, second],
            )?;
        }
        return Ok(());
    }
    let Some(payload) = decode_payload::<DuelResultPayload>(record)? else {
        return Ok(());
    };
    let scores = duel_scores(&payload)?;
    let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
        return Ok(());
    };
    conn.execute(
        "DELETE FROM duel_results WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
        params![profile_id, payload.first, payload.second],
    )?;
    for score in scores {
        conn.execute(
            "INSERT INTO duel_results (profile_id, first, second, score) VALUES (?1, ?2, ?3, ?4)",
            params![profile_id, payload.first, payload.second, score],
        )?;
    }
    Ok(())
}

fn apply_duel_skip(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "duel_skips")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        if let Some((profile_name, first, second)) = split_key_3(&record.entity_key)
            && let Some(profile_id) = resolve_profile_id(conn, profile_name)?
        {
            conn.execute(
                "DELETE FROM duel_skips WHERE profile_id = ?1 AND first = ?2 AND second = ?3",
                params![profile_id, first, second],
            )?;
        }
        return Ok(());
    }
    let Some(payload) = decode_payload::<DuelSkipPayload>(record)? else {
        return Ok(());
    };
    let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
        return Ok(());
    };
    conn.execute(
        "INSERT OR IGNORE INTO duel_skips (profile_id, first, second) VALUES (?1, ?2, ?3)",
        params![profile_id, payload.first, payload.second],
    )?;
    Ok(())
}

fn apply_show_prefs(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "show_preferences")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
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
    let Some(payload) = decode_payload::<ShowPrefsPayload>(record)? else {
        return Ok(());
    };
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
    Ok(())
}

fn apply_followed_show(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "followed_shows")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        conn.execute("DELETE FROM followed_shows WHERE series_id = ?1", [&record.entity_key])?;
        return Ok(());
    }
    let Some(payload) = decode_payload::<FollowedShowPayload>(record)? else {
        return Ok(());
    };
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
    Ok(())
}

fn apply_torrent_quality(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "torrent_quality")? {
        return Ok(());
    }
    if record.deleted_at.is_some() {
        if let Some(profile_id) = resolve_profile_id(conn, &record.entity_key)? {
            conn.execute("DELETE FROM torrent_quality WHERE profile_id = ?1", [profile_id])?;
        }
        return Ok(());
    }
    let Some(payload) = decode_payload::<TorrentQualityPayload>(record)? else {
        return Ok(());
    };
    let Some(profile_id) = resolve_profile_id(conn, &payload.profile)? else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO torrent_quality (profile_id, value) VALUES (?1, ?2)
         ON CONFLICT(profile_id) DO UPDATE SET value = excluded.value",
        params![profile_id, payload.value],
    )?;
    Ok(())
}

fn apply_torrent_settings(conn: &Connection, record: &SyncRecord) -> AppResult<()> {
    if !table_exists(conn, "torrent_settings")? || record.deleted_at.is_some() {
        return Ok(());
    }
    let Some(payload) = decode_payload::<TorrentSettingsPayload>(record)? else {
        return Ok(());
    };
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
    Ok(())
}

pub(super) fn apply_entity_mutation(
    conn: &Connection,
    record: &SyncRecord,
    tombstoned_profiles: &HashSet<String>,
) -> AppResult<()> {
    match record.entity_type.as_str() {
        ENTITY_PROFILE => apply_profile(conn, record, tombstoned_profiles),
        ENTITY_LIBRARY_ENTRY => apply_library_entry(conn, record),
        ENTITY_WATCH_PROGRESS => apply_watch_progress(conn, record),
        ENTITY_SEASON_RATING => apply_season_rating(conn, record),
        ENTITY_RANKING_SYSTEM => apply_ranking_system(conn, record),
        ENTITY_DUEL_RESULT => apply_duel_result(conn, record),
        ENTITY_DUEL_SKIP => apply_duel_skip(conn, record),
        ENTITY_SHOW_PREFS => apply_show_prefs(conn, record),
        ENTITY_FOLLOWED_SHOW => apply_followed_show(conn, record),
        ENTITY_TORRENT_QUALITY => apply_torrent_quality(conn, record),
        ENTITY_TORRENT_SETTINGS => apply_torrent_settings(conn, record),
        other => Err(AppError::bad_request(format!("Unknown sync entity type: {other}"))),
    }
}
