use rusqlite::Connection;

use crate::clock::now_ms;
use super::record::{Detail, is_fresh, load_meta};
use super::schema::{TOP_RATED_ORDER, create};

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    create(&conn).unwrap();
    conn
}

fn explain(conn: &Connection, sql: &str) -> Vec<String> {
    let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn assert_indexed_without_temp_sort(conn: &Connection, sql: &str, expected_index: &str) {
    let plan = explain(conn, sql);
    assert!(
        plan.iter().any(|line| line.contains(expected_index)),
        "expected index {expected_index} for `{sql}`, got: {plan:?}"
    );
    assert!(
        !plan.iter().any(|line| line.contains("USE TEMP B-TREE")),
        "unexpected temp B-tree sort for `{sql}`, got: {plan:?}"
    );
}

#[test]
fn hot_catalog_browse_trending_and_episode_queries_use_indexes() {
    let conn = memory_db();

    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE kind <> 'episode' ORDER BY trending_rank IS NULL, trending_rank, year DESC, title COLLATE NOCASE, id LIMIT 25",
        "titles_browse_ranked",
    );
    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE kind = 'movie' ORDER BY trending_rank IS NULL, trending_rank, year DESC, title COLLATE NOCASE, id LIMIT 25",
        "titles_kind_ranked",
    );
    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE kind <> 'episode' AND anime = 1 ORDER BY anime_rank IS NULL, anime_rank, year DESC, title COLLATE NOCASE, id LIMIT 25",
        "titles_anime_ranked",
    );
    assert_indexed_without_temp_sort(
        &conn,
        &format!("SELECT id FROM titles WHERE kind <> 'episode' ORDER BY {TOP_RATED_ORDER} LIMIT 25"),
        "titles_top_rated",
    );
    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE trending_rank IS NOT NULL AND kind <> 'episode' ORDER BY trending_rank, kind DESC, id LIMIT 25",
        "titles_trending_active",
    );
    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE kind = 'episode' AND series_id = 'tt0000001' AND season = 1 AND episode IS NOT NULL ORDER BY season, episode, id LIMIT 25",
        "titles_episodes",
    );
}

#[test]
fn load_meta_reads_verified_at_and_checks_freshness() {
    let conn = memory_db();
    let now = now_ms();
    let detail = serde_json::to_string(&Detail::default()).unwrap();
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, genres, anime, detail, updated_at, verified_at)
         VALUES ('tt100', 'movie', 'Sample', 'sample', '[]', 0, ?1, ?2, ?3)",
        rusqlite::params![detail, now, now - 1_000],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, genres, anime, detail, updated_at, verified_at)
         VALUES ('tt200', 'movie', 'Unverified', 'unverified', '[]', 0, ?1, ?2, NULL)",
        rusqlite::params![detail, now],
    )
    .unwrap();

    let (record, updated_at, verified_at) = load_meta(&conn, "tt100").unwrap().unwrap();
    assert_eq!(record.id, "tt100");
    assert_eq!(updated_at, now);
    assert!(is_fresh(verified_at, 60_000));
    assert!(!is_fresh(verified_at, 500));

    let (_, _, missing_verified) = load_meta(&conn, "tt200").unwrap().unwrap();
    assert!(!is_fresh(missing_verified, 60_000));
}
