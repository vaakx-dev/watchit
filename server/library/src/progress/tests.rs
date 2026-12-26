use axum::http::StatusCode;
use rusqlite::Connection;
use watchit_catalog::MediaKind;

use super::routes::{EpisodeProgressSnapshot, dismiss_continue_watching, restore_progress, save_progress, validate_episode_snapshots};
use super::rules::{Outcome, classify};
use super::store;
use crate::entries::{self, PersonalPatch};
use crate::status::Status;
use crate::titles::TitleRef;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }

    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE profiles (id INTEGER PRIMARY KEY);
         INSERT INTO profiles (id) VALUES (1);",
    )
    .unwrap();
    conn.execute_batch(entries::TABLE).unwrap();
    conn.execute_batch(store::TABLE).unwrap();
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

#[test]
fn classify_boundaries_and_seeded_monotonicity() {
    assert_eq!(classify(0.0, 3600.0), Outcome::Clear);
    assert_eq!(classify(179.9, 3600.0), Outcome::Clear);
    assert_eq!(classify(180.0, 3600.0), Outcome::Resume);
    assert_eq!(classify(3240.0, 3600.0), Outcome::Resume);
    assert_eq!(classify(3240.1, 3600.0), Outcome::Watched);
    assert_eq!(classify(299.0, 300.0), Outcome::Watched);
    assert_eq!(classify(100.0, 299.0), Outcome::Clear);
    assert_eq!(classify(298.5, 299.0), Outcome::Watched);

    let mut rng = Rng(0x900D_F00D_1122_3344);
    for _ in 0..300 {
        let duration = 10.0 + rng.unit() * 14_400.0;
        let first = rng.unit() * duration;
        let second = first + rng.unit() * (duration - first);
        let rank = |outcome| match outcome {
            Outcome::Clear => 0,
            Outcome::Resume => 1,
            Outcome::Watched => 2,
        };
        assert!(rank(classify(first, duration)) <= rank(classify(second, duration)));
    }
}

#[test]
fn watched_episode_clears_progress_and_empty_entry_is_dropped() {
    let mut conn = memory_db();
    let episode = TitleRef::new("tt1000:1:2", MediaKind::Episode);

    store::put(&conn, 1, "tt1000:1:2", 600.0, 2400.0).unwrap();
    entries::apply(
        &mut conn,
        1,
        "tt1000:1:2",
        &episode,
        &PersonalPatch {
            opened: Some(true),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    assert!(store::get(&conn, 1, "tt1000:1:2").unwrap().is_some());

    let series_id: Option<String> = conn
        .query_row(
            "SELECT series_id FROM library_entries WHERE profile_id = 1 AND id = 'tt1000:1:2'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(series_id.as_deref(), Some("tt1000"));

    entries::apply(
        &mut conn,
        1,
        "tt1000:1:2",
        &episode,
        &PersonalPatch {
            status: Some(Some(Status::Watched)),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    assert!(store::get(&conn, 1, "tt1000:1:2").unwrap().is_none());
    assert_eq!(entries::entry(&conn, 1, "tt1000:1:2").unwrap().status, Some(Status::Watched));

    let movie = TitleRef::new("tt2000", MediaKind::Movie);
    entries::apply(
        &mut conn,
        1,
        "tt2000",
        &movie,
        &PersonalPatch {
            favorite: Some(true),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    let count = |conn: &Connection| -> i64 {
        conn.query_row("SELECT COUNT(*) FROM library_entries WHERE profile_id = 1", [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count(&conn), 2);

    entries::apply(
        &mut conn,
        1,
        "tt2000",
        &movie,
        &PersonalPatch {
            favorite: Some(false),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    assert_eq!(count(&conn), 1);
}

#[test]
fn library_episode_and_opened_queries_use_indexes() {
    let conn = memory_db();

    let last_opened = explain(
        &conn,
        "SELECT e.id, e.opened_at, w.id IS NOT NULL
         FROM library_entries e LEFT JOIN watch_progress w ON w.profile_id = e.profile_id AND w.id = e.id
         WHERE e.profile_id = 1 AND e.series_id = 'tt1000' AND e.opened_at IS NOT NULL
         ORDER BY e.opened_at DESC LIMIT 1",
    );
    assert!(
        last_opened.iter().any(|line| line.contains("library_entries_series_opened")),
        "expected library_entries_series_opened index, got: {last_opened:?}"
    );
    assert!(
        !last_opened.iter().any(|line| line.contains("USE TEMP B-TREE")),
        "unexpected temp sort: {last_opened:?}"
    );

    let opened_cte = explain(
        &conn,
        "SELECT COALESCE(series_id, id) AS id, MAX(opened_at) AS opened_at
         FROM library_entries WHERE profile_id = 1 AND opened_at IS NOT NULL GROUP BY 1",
    );
    assert!(
        opened_cte.iter().any(|line| line.contains("library_entries_opened")),
        "expected library_entries_opened covering index, got: {opened_cte:?}"
    );
}

#[test]
fn dismiss_clears_active_status_and_series_progress_while_keeping_watched_status() {
    let mut conn = memory_db();
    let series = TitleRef::new("tt3000", MediaKind::Series);
    entries::apply(
        &mut conn,
        1,
        "tt3000",
        &series,
        &PersonalPatch {
            status: Some(Some(Status::Watching)),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    store::put(&conn, 1, "tt3000", 120.0, 2400.0).unwrap();
    store::put(&conn, 1, "tt3000:1:1", 300.0, 2400.0).unwrap();

    let dismissed = dismiss_continue_watching(&mut conn, 1, "tt3000").unwrap();
    assert_eq!(dismissed.previous_status, Some(Status::Watching));
    assert!(dismissed.previous_resume.is_some());
    assert_eq!(dismissed.previous_episode_progress.len(), 1);
    assert_eq!(dismissed.previous_episode_progress[0].id, "tt3000:1:1");
    assert!(dismissed.resume.is_none());
    assert!(dismissed.entry.status.is_none());
    assert!(store::get(&conn, 1, "tt3000").unwrap().is_none());
    assert!(store::get(&conn, 1, "tt3000:1:1").unwrap().is_none());
    let row_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM library_entries WHERE profile_id = 1 AND id = 'tt3000'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(row_count, 0);

    let movie = TitleRef::new("tt4000", MediaKind::Movie);
    entries::apply(
        &mut conn,
        1,
        "tt4000",
        &movie,
        &PersonalPatch {
            status: Some(Some(Status::Watched)),
            ..PersonalPatch::default()
        },
    )
    .unwrap();
    store::put(&conn, 1, "tt4000", 500.0, 5400.0).unwrap();

    let movie_dismissed = dismiss_continue_watching(&mut conn, 1, "tt4000").unwrap();
    assert_eq!(movie_dismissed.previous_status, Some(Status::Watched));
    assert_eq!(movie_dismissed.entry.status, Some(Status::Watched));
    assert!(store::get(&conn, 1, "tt4000").unwrap().is_none());
}

#[test]
fn restore_validates_episode_ids_and_writes_atomically_with_fk_unauthorized() {
    let valid = validate_episode_snapshots(
        "tt0903747",
        &[
            EpisodeProgressSnapshot {
                id: "tt0903747:1:1".into(),
                position_seconds: 300.0,
                duration_seconds: 2400.0,
            },
            EpisodeProgressSnapshot {
                id: "tt0903747".into(),
                position_seconds: 120.0,
                duration_seconds: 2400.0,
            },
        ],
    )
    .unwrap();
    assert_eq!(valid.len(), 2);

    let foreign = validate_episode_snapshots(
        "tt0903747",
        &[EpisodeProgressSnapshot {
            id: "tt0133093:1:1".into(),
            position_seconds: 300.0,
            duration_seconds: 2400.0,
        }],
    )
    .unwrap_err();
    assert_eq!(foreign.status, StatusCode::BAD_REQUEST);

    let garbage = validate_episode_snapshots(
        "tt0903747",
        &[EpisodeProgressSnapshot {
            id: "not-a-valid-id".into(),
            position_seconds: 300.0,
            duration_seconds: 2400.0,
        }],
    )
    .unwrap_err();
    assert_eq!(garbage.status, StatusCode::BAD_REQUEST);

    let mut conn = memory_db();
    let series = TitleRef::new("tt0903747", MediaKind::Series);
    let saved = save_progress(&mut conn, 1, "tt0903747", &series, 500.0, 2400.0).unwrap();
    assert!(saved.resume.is_some());
    assert!(saved.entry.last_opened_at.is_some());

    let restored = restore_progress(
        &mut conn,
        1,
        "tt0903747",
        Some(Status::Watching),
        Some(&series),
        Some((600.0, 2400.0)),
        &[("tt0903747:1:1".into(), 300.0, 2400.0)],
    )
    .unwrap();
    assert_eq!(restored.entry.status, Some(Status::Watching));
    assert!(store::get(&conn, 1, "tt0903747:1:1").unwrap().is_some());

    let deleted_profile_save = save_progress(&mut conn, 999, "tt0903747", &series, 500.0, 2400.0)
        .err()
        .unwrap();
    assert_eq!(deleted_profile_save.status, StatusCode::UNAUTHORIZED);

    let deleted_profile_entry = entries::apply(
        &mut conn,
        999,
        "tt0903747",
        &series,
        &PersonalPatch {
            favorite: Some(true),
            ..PersonalPatch::default()
        },
    )
    .unwrap_err();
    assert_eq!(deleted_profile_entry.status, StatusCode::UNAUTHORIZED);
}
