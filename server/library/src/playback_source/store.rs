use rusqlite::{Connection, OptionalExtension, params};
use watchit_core::{AppError, AppResult};

pub const TABLE: &str = "
  CREATE TABLE IF NOT EXISTS playback_sources (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    source TEXT NOT NULL,
    PRIMARY KEY (profile_id, id)
  ) WITHOUT ROWID;
";

pub fn get(conn: &Connection, profile: i64, id: &str) -> AppResult<Option<String>> {
    let source = conn
        .prepare_cached("SELECT source FROM playback_sources WHERE profile_id = ?1 AND id = ?2")?
        .query_row(params![profile, id], |row| row.get(0))
        .optional()?;
    Ok(source)
}

fn valid_source(source: &str) -> bool {
    if let Some((kind, file)) = source.split_once(':') {
        let separator = match kind {
            "pc" => ':',
            "local" | "torrent" => '/',
            _ => return false,
        };
        let Some((hash, index)) = file.split_once(separator) else {
            return false;
        };
        return hash.len() == 40
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            && ((kind == "torrent" && index.is_empty()) || index.parse::<u32>().is_ok_and(|value| value.to_string() == index));
    }
    let mut bytes = source.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && source.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn put(conn: &Connection, profile: i64, id: &str, source: Option<&str>) -> AppResult<()> {
    match source {
        Some(source) if !valid_source(source) => return Err(AppError::bad_request("Invalid playback source")),
        Some(source) => {
            conn.prepare_cached(
                "INSERT INTO playback_sources (profile_id, id, source) VALUES (?1, ?2, ?3)
                 ON CONFLICT(profile_id, id) DO UPDATE SET source = excluded.source",
            )?
            .execute(params![profile, id, source])
            .map_err(crate::write_error)?;
        }
        None => {
            conn.prepare_cached("DELETE FROM playback_sources WHERE profile_id = ?1 AND id = ?2")?
                .execute(params![profile, id])?;
        }
    }
    Ok(())
}
