use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use watchit_core::{AppError, AppResult};

pub(crate) fn by_profile(conn: &Connection, titles: &HashSet<String>) -> AppResult<Vec<HashSet<String>>> {
    let ids = serde_json::to_string(titles).map_err(AppError::internal)?;
    let mut query = conn.prepare_cached(
        "SELECT p.id, e.id FROM profiles p
         LEFT JOIN library_entries e ON e.profile_id = p.id
             AND e.id IN (SELECT value FROM json_each(?1)) AND e.status = 'watched'",
    )?;
    let mut profiles = HashMap::<i64, HashSet<String>>::new();
    let mut rows = query.query([ids])?;
    while let Some(row) = rows.next()? {
        let watched = profiles.entry(row.get(0)?).or_default();
        if let Some(id) = row.get(1)? {
            watched.insert(id);
        }
    }
    Ok(profiles.into_values().collect())
}

pub(super) fn shared(conn: &Connection, titles: &HashSet<String>) -> AppResult<HashSet<String>> {
    let mut profiles = by_profile(conn, titles)?.into_iter();
    let mut shared = profiles.next().unwrap_or_default();
    for watched in profiles {
        shared.retain(|id| watched.contains(id));
    }
    Ok(shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_cleanup_requires_every_viewer_including_empty_profiles() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE profiles(id INTEGER PRIMARY KEY);
             CREATE TABLE library_entries(profile_id INTEGER, id TEXT, status TEXT, PRIMARY KEY(profile_id, id));
             INSERT INTO profiles VALUES (1), (2);
             INSERT INTO library_entries VALUES (1, 'episode', 'watched'), (1, 'other', 'watched'), (2, 'other', 'watched');",
        )
        .unwrap();
        let titles = HashSet::from(["episode".to_owned()]);
        assert!(shared(&db, &titles).unwrap().is_empty());
        db.execute("INSERT INTO library_entries VALUES (2, 'episode', 'watched')", []).unwrap();
        assert_eq!(shared(&db, &titles).unwrap(), titles);
        db.execute("INSERT INTO profiles VALUES (3)", []).unwrap();
        assert!(shared(&db, &titles).unwrap().is_empty());
    }
}
