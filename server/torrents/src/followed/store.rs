use rusqlite::{Connection, OptionalExtension, params};
use watchit_core::AppResult;

use super::{DEFAULT_AHEAD_COUNT, FollowedShow, clamp_ahead_count};
use crate::quality::QualityProfile;

pub fn create_table(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS followed_shows (
            series_id TEXT PRIMARY KEY,
            ahead_count INTEGER NOT NULL DEFAULT 2,
            quality_profile TEXT,
            created_at INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

fn profile_to_str(profile: QualityProfile) -> &'static str {
    match profile {
        QualityProfile::Compact => "compact",
        QualityProfile::Balanced => "balanced",
        QualityProfile::Best => "best",
    }
}

fn parse_profile(value: Option<String>) -> Option<QualityProfile> {
    match value.as_deref() {
        Some("compact") => Some(QualityProfile::Compact),
        Some("balanced") => Some(QualityProfile::Balanced),
        Some("best") => Some(QualityProfile::Best),
        _ => None,
    }
}

pub fn list(conn: &Connection) -> AppResult<Vec<FollowedShow>> {
    let mut query = conn.prepare_cached(
        "SELECT series_id, ahead_count, quality_profile, created_at
         FROM followed_shows
         ORDER BY created_at DESC, series_id ASC",
    )?;
    let rows = query.query_map([], |row| {
        let count = row.get::<_, i64>(1)?.max(1) as u32;
        Ok(FollowedShow {
            series_id: row.get(0)?,
            ahead_count: clamp_ahead_count(count),
            quality_profile: parse_profile(row.get(2)?),
            created_at: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn get(conn: &Connection, series_id: &str) -> AppResult<Option<FollowedShow>> {
    let found = conn
        .prepare_cached(
            "SELECT series_id, ahead_count, quality_profile, created_at
             FROM followed_shows
             WHERE series_id = ?1",
        )?
        .query_row([series_id], |row| {
            let count = row.get::<_, i64>(1)?.max(1) as u32;
            Ok(FollowedShow {
                series_id: row.get(0)?,
                ahead_count: clamp_ahead_count(count),
                quality_profile: parse_profile(row.get(2)?),
                created_at: row.get(3)?,
            })
        })
        .optional()?;
    Ok(found)
}

pub fn upsert(
    conn: &Connection,
    series_id: &str,
    ahead_count: Option<u32>,
    quality_profile: Option<Option<QualityProfile>>,
    now: i64,
) -> AppResult<FollowedShow> {
    let existing = get(conn, series_id)?;
    let count = clamp_ahead_count(
        ahead_count
            .or_else(|| existing.as_ref().map(|show| show.ahead_count))
            .unwrap_or(DEFAULT_AHEAD_COUNT),
    );
    let profile = match quality_profile {
        Some(updated) => updated,
        None => existing.as_ref().and_then(|show| show.quality_profile),
    };
    let created_at = existing.as_ref().map_or(now, |show| show.created_at);
    conn.execute(
        "INSERT INTO followed_shows (series_id, ahead_count, quality_profile, created_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (series_id) DO UPDATE SET
            ahead_count = excluded.ahead_count,
            quality_profile = excluded.quality_profile",
        params![series_id, i64::from(count), profile.map(profile_to_str), created_at],
    )?;
    Ok(FollowedShow {
        series_id: series_id.to_owned(),
        ahead_count: count,
        quality_profile: profile,
        created_at,
    })
}

pub fn remove(conn: &Connection, series_id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM followed_shows WHERE series_id = ?1", [series_id])?;
    Ok(())
}

pub fn series_episodes(conn: &Connection, series_id: &str) -> AppResult<Vec<(u32, u32, String)>> {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'titles')",
        [],
        |row| row.get(0),
    )?;
    if !has_table {
        return Ok(Vec::new());
    }
    let mut query = conn.prepare_cached(
        "SELECT season, episode, id
         FROM titles
         WHERE kind = 'episode' AND series_id = ?1 AND season IS NOT NULL AND season > 0 AND episode IS NOT NULL
         ORDER BY season ASC, episode ASC, id ASC",
    )?;
    let rows = query.query_map([series_id], |row| {
        Ok((
            row.get::<_, i64>(0)?.max(0) as u32,
            row.get::<_, i64>(1)?.max(0) as u32,
            row.get::<_, String>(2)?,
        ))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_updates_clamps_and_removes_followed_shows() {
        let conn = Connection::open_in_memory().expect("in-memory db");
        create_table(&conn).expect("create followed_shows");

        let inserted = upsert(&conn, "tt0903747", Some(99), Some(Some(QualityProfile::Compact)), 1_000).expect("upsert");
        assert_eq!(inserted.ahead_count, 5);
        assert_eq!(inserted.quality_profile, Some(QualityProfile::Compact));
        assert_eq!(inserted.created_at, 1_000);

        let updated = upsert(&conn, "tt0903747", Some(0), None, 2_000).expect("update");
        assert_eq!(updated.ahead_count, 1);
        assert_eq!(updated.quality_profile, Some(QualityProfile::Compact));
        assert_eq!(updated.created_at, 1_000);

        let second = upsert(&conn, "tt0944947", None, None, 3_000).expect("second");
        assert_eq!(second.ahead_count, DEFAULT_AHEAD_COUNT);
        assert_eq!(second.quality_profile, None);

        let all = list(&conn).expect("list");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].series_id, "tt0944947");
        assert_eq!(all[1].series_id, "tt0903747");

        remove(&conn, "tt0903747").expect("remove");
        let remaining = list(&conn).expect("list after remove");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].series_id, "tt0944947");
    }
}
