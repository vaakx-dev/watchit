use rusqlite::{Connection, TransactionBehavior, params};
use watchit_core::{AppError, AppResult};

use crate::clock::now_ms;

pub const TABLE: &str = "
  CREATE TABLE IF NOT EXISTS recent_searches (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    query TEXT NOT NULL,
    searched_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, key)
  ) WITHOUT ROWID;
";

const KEEP: i64 = 10;
const MAX_UTF16_UNITS: usize = 200;

fn key(query: &str) -> String {
    query.to_lowercase()
}

pub fn list(conn: &Connection, profile: i64) -> AppResult<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT query FROM recent_searches WHERE profile_id = ?1 ORDER BY searched_at DESC, key ASC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![profile, KEEP], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn remember(conn: &mut Connection, profile: i64, query: &str) -> AppResult<()> {
    let query = query.trim();
    if query.is_empty() || query.encode_utf16().count() > MAX_UTF16_UNITS {
        return Err(AppError::bad_request("A search must be 1 to 200 characters."));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.prepare_cached(
        "INSERT INTO recent_searches (profile_id, key, query, searched_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(profile_id, key) DO UPDATE SET query = excluded.query, searched_at = excluded.searched_at",
    )?
    .execute(params![profile, key(query), query, now_ms()])
    .map_err(crate::write_error)?;
    tx.prepare_cached(
        "DELETE FROM recent_searches WHERE profile_id = ?1 AND key NOT IN
         (SELECT key FROM recent_searches WHERE profile_id = ?1 ORDER BY searched_at DESC, key ASC LIMIT ?2)",
    )?
    .execute(params![profile, KEEP])?;
    tx.commit()?;
    Ok(())
}

pub fn forget(conn: &Connection, profile: i64, query: &str) -> AppResult<()> {
    conn.prepare_cached("DELETE FROM recent_searches WHERE profile_id = ?1 AND key = ?2")?
        .execute(params![profile, key(query.trim())])?;
    Ok(())
}

pub fn clear(conn: &Connection, profile: i64) -> AppResult<()> {
    conn.prepare_cached("DELETE FROM recent_searches WHERE profile_id = ?1")?
        .execute([profile])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use rusqlite::Connection;

    use super::{TABLE, forget, list, remember};

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE profiles (id INTEGER PRIMARY KEY);
             INSERT INTO profiles (id) VALUES (1);",
        )
        .unwrap();
        conn.execute_batch(TABLE).unwrap();
        conn
    }

    #[test]
    fn remember_enforces_utf16_limit_prunes_atomically_and_forgets_dot_queries() {
        let mut conn = memory_db();

        let over_utf16 = "\u{1F600}".repeat(101);
        assert_eq!(over_utf16.chars().count(), 101);
        assert_eq!(over_utf16.encode_utf16().count(), 202);
        assert_eq!(remember(&mut conn, 1, &over_utf16).unwrap_err().status, StatusCode::BAD_REQUEST);

        let exact_utf16 = "\u{1F600}".repeat(100);
        assert_eq!(exact_utf16.encode_utf16().count(), 200);
        remember(&mut conn, 1, &exact_utf16).unwrap();

        remember(&mut conn, 1, ".").unwrap();
        remember(&mut conn, 1, "..").unwrap();
        assert!(list(&conn, 1).unwrap().contains(&".".to_owned()));
        assert!(list(&conn, 1).unwrap().contains(&"..".to_owned()));

        forget(&conn, 1, ".").unwrap();
        forget(&conn, 1, "..").unwrap();
        assert!(!list(&conn, 1).unwrap().contains(&".".to_owned()));
        assert!(!list(&conn, 1).unwrap().contains(&"..".to_owned()));

        for index in 0..15 {
            remember(&mut conn, 1, &format!("query-{index:02}")).unwrap();
        }
        assert_eq!(list(&conn, 1).unwrap().len(), 10);

        let missing_profile = remember(&mut conn, 999, "matrix").unwrap_err();
        assert_eq!(missing_profile.status, StatusCode::UNAUTHORIZED);
    }
}
