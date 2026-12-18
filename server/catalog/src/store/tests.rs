use rusqlite::Connection;

use crate::clock::now_ms;
use crate::model::CatalogKind;
use super::browse::kind_condition;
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
        &format!(
            "SELECT id FROM titles WHERE {} ORDER BY trending_rank IS NULL, trending_rank, year DESC, title COLLATE NOCASE, id LIMIT 25",
            kind_condition(CatalogKind::Movie)
        ),
        "titles_kind_ranked",
    );
    assert_indexed_without_temp_sort(
        &conn,
        &format!(
            "SELECT id FROM titles WHERE {} ORDER BY year DESC, title COLLATE NOCASE, id LIMIT 25",
            kind_condition(CatalogKind::Series)
        ),
        "titles_kind_year",
    );
    assert_indexed_without_temp_sort(
        &conn,
        &format!(
            "SELECT id FROM titles WHERE {} ORDER BY title COLLATE NOCASE, id LIMIT 25",
            kind_condition(CatalogKind::Movie)
        ),
        "titles_kind_title",
    );
    assert_indexed_without_temp_sort(
        &conn,
        &format!(
            "SELECT id FROM titles WHERE {} ORDER BY {TOP_RATED_ORDER} LIMIT 25",
            kind_condition(CatalogKind::Series)
        ),
        "titles_kind_top_rated",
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
        &format!(
            "SELECT id FROM titles WHERE trending_rank IS NOT NULL AND {} ORDER BY trending_rank, kind DESC, id LIMIT 25",
            kind_condition(CatalogKind::Movie)
        ),
        "titles_kind_trending_active",
    );
    assert_indexed_without_temp_sort(
        &conn,
        "SELECT id FROM titles WHERE kind = 'episode' AND series_id = 'tt0000001' AND season = 1 AND episode IS NOT NULL ORDER BY season, episode, id LIMIT 25",
        "titles_episodes",
    );
    let season_counts_plan = explain(
        &conn,
        "SELECT titles.series_id, COUNT(DISTINCT titles.season) FROM titles
         WHERE titles.kind = 'episode' AND titles.series_id IN (SELECT value FROM json_each('[\"tt1\",\"tt2\"]'))
           AND titles.season IS NOT NULL AND titles.episode IS NOT NULL AND titles.season > 0
         GROUP BY titles.series_id",
    );
    assert!(
        season_counts_plan.iter().any(|line| line.contains("titles_episodes")),
        "expected titles_episodes for season_counts, got: {season_counts_plan:?}"
    );
}

#[test]
fn schema_upgrade_replaces_unscoped_kind_indexes_and_populates_stats() {
    let conn = memory_db();
    let now = now_ms();
    let detail = serde_json::to_string(&Detail::default()).unwrap();
    conn.execute_batch(
        "DROP INDEX titles_kind_year;
         DROP INDEX titles_kind_title;
         DROP INDEX titles_kind_top_rated;
         DROP INDEX titles_kind_ranked;
         CREATE INDEX titles_kind_year ON titles(kind, year DESC, title COLLATE NOCASE, id);
         CREATE INDEX titles_kind_title ON titles(kind, title COLLATE NOCASE, id);
         CREATE INDEX titles_kind_top_rated ON titles(kind, (imdb_rating IS NOT NULL AND COALESCE(popularity, 0) >= 0.2) DESC, imdb_rating DESC, year DESC, title COLLATE NOCASE, id);
         CREATE INDEX titles_kind_ranked ON titles(kind, trending_rank IS NULL, trending_rank, year DESC, title COLLATE NOCASE, id);",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, genres, anime, detail, updated_at)
         VALUES ('tt001', 'movie', 'Movie', 'movie', '[]', 0, ?1, ?2)",
        rusqlite::params![detail, now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, genres, anime, series_id, season, episode, detail, updated_at)
         VALUES ('tt002:1:1', 'episode', 'Ep 1', 'ep 1', '[]', 0, 'tt002', 1, 1, ?1, ?2)",
        rusqlite::params![detail, now],
    )
    .unwrap();

    create(&conn).unwrap();

    for name in [
        "titles_kind_year",
        "titles_kind_title",
        "titles_kind_top_rated",
        "titles_kind_ranked",
    ] {
        let sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [name],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            sql.contains("WHERE kind <> 'episode'"),
            "expected partial predicate on {name}, got: {sql}"
        );
    }
    let stat_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'titles'", [], |row| row.get(0))
        .unwrap();
    assert!(stat_count >= 1);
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

#[test]
fn trending_entries_include_backdrop_and_synopsis_only_for_top_hero_picks() {
    let conn = memory_db();
    let now = now_ms();
    let with_backdrop = serde_json::to_string(&Detail {
        synopsis: "A crew crosses a wormhole.".into(),
        background: Some("https://images.metahub.space/background/medium/tt0816692/img".into()),
        ..Detail::default()
    })
    .unwrap();
    let without_backdrop = serde_json::to_string(&Detail {
        synopsis: "A quiet coastal town.".into(),
        background: None,
        ..Detail::default()
    })
    .unwrap();
    let poster = watchit_artwork::ImageKey::for_source("https://images.metahub.space/poster/small/tt0000002/img")
        .unwrap()
        .0;
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, poster, genres, anime, trending_rank, detail, updated_at)
         VALUES ('tt0816692', 'movie', 'Interstellar', 'interstellar', NULL, '[\"Sci-Fi\"]', 0, 1, ?1, ?2)",
        rusqlite::params![with_backdrop, now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO titles (id, kind, title, search, poster, genres, anime, trending_rank, detail, updated_at)
         VALUES ('tt0000002', 'movie', 'Harbor', 'harbor', ?1, '[\"Drama\"]', 0, 2, ?2, ?3)",
        rusqlite::params![poster.as_str(), without_backdrop, now],
    )
    .unwrap();
    for rank in 3..=6 {
        let id = format!("tt000000{rank}");
        let detail = serde_json::to_string(&Detail {
            synopsis: format!("Synopsis for rank {rank}."),
            ..Detail::default()
        })
        .unwrap();
        conn.execute(
            "INSERT INTO titles (id, kind, title, search, poster, genres, anime, trending_rank, detail, updated_at)
             VALUES (?1, 'movie', ?2, ?2, NULL, '[\"Drama\"]', 0, ?3, ?4, ?5)",
            rusqlite::params![id, format!("Title {rank}"), rank, detail, now],
        )
        .unwrap();
    }

    let (plain_rows, _) = super::trending::query_rows(&conn, crate::model::CatalogKind::All, 1, &[], false).unwrap();
    let plain_entries = super::trending::into_entries(plain_rows, &watchit_artwork::ImageSet::default());
    assert_eq!(plain_entries.len(), 6);
    assert!(plain_entries.iter().all(|entry| entry.backdrop.is_none() && entry.synopsis.is_none()));

    let (hero_rows, has_next) = super::trending::query_rows(&conn, crate::model::CatalogKind::All, 1, &[], true).unwrap();
    assert!(!has_next);
    let hero_entries = super::trending::into_entries(hero_rows, &watchit_artwork::ImageSet::default());
    assert_eq!(hero_entries.len(), 6);
    assert_eq!(
        hero_entries[0].backdrop.as_deref(),
        Some("https://live.metahub.space/background/large/tt0816692/img")
    );
    assert_eq!(hero_entries[0].synopsis.as_deref(), Some("A crew crosses a wormhole."));
    assert_eq!(hero_entries[1].backdrop.as_deref(), Some(hero_entries[1].entry.artwork.as_str()));
    assert!(!hero_entries[1].entry.artwork.is_empty());
    assert_eq!(hero_entries[1].synopsis.as_deref(), Some("A quiet coastal town."));
    assert!(hero_entries[4].synopsis.is_some());
    assert!(hero_entries[5].backdrop.is_none());
    assert!(hero_entries[5].synopsis.is_none());
}
