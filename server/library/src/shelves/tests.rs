use rusqlite::Connection;
use watchit_catalog::CatalogKind;

use super::query::{LibrarySort, Shelf, continue_page, counts, shelf_page};
use crate::entries;
use crate::progress;
use crate::status::Status;

fn shelf_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE profiles (id INTEGER PRIMARY KEY);
         INSERT INTO profiles (id) VALUES (1), (2);
         CREATE TABLE titles (
           id TEXT PRIMARY KEY,
           kind TEXT NOT NULL CHECK (kind IN ('movie', 'series', 'episode')),
           title TEXT NOT NULL,
           year INTEGER,
           anime INTEGER NOT NULL CHECK (anime IN (0, 1))
         );",
    )
    .unwrap();
    conn.execute_batch(entries::TABLE).unwrap();
    conn.execute_batch(progress::TABLE).unwrap();
    conn
}

#[test]
fn shelves_preserve_implicit_episode_progress_counts_profiles_and_ordering() {
    let conn = shelf_db();
    conn.execute_batch(
        "INSERT INTO titles (id, kind, title, year, anime) VALUES
           ('m1', 'movie', 'beta', 2022, 0),
           ('m2', 'movie', 'Alpha', 2024, 1),
           ('s1', 'series', 'Show One', 2021, 0),
           ('s1:1:1', 'episode', 'Ep 1', 2021, 0),
           ('s2', 'series', 'Show Two', 2020, 1),
           ('s2:1:1', 'episode', 'Ep 1', 2020, 1),
           ('s3', 'series', 'Show Three', 2023, 0),
           ('s3:1:1', 'episode', 'Ep 1', 2023, 0),
           ('s3:1:2', 'episode', 'Ep 2', 2023, 0),
           ('p2m', 'movie', 'Other Profile', 2025, 0);

         INSERT INTO library_entries (profile_id, id, series_id, rating, status, favorite, recommended, saved, opened_at, position) VALUES
           (1, 'm1', NULL, 4.5, 'watching', 1, 0, 1, '2026-01-15T00:00:00Z', 2),
           (1, 'm2', NULL, 4.5, 'want', 0, 1, 0, '2026-01-10T00:00:00Z', 1),
           (1, 's1', NULL, 5.0, 'watching', 1, 0, 0, '2026-01-01T00:00:00Z', 1),
           (1, 's1:1:1', 's1', NULL, 'watched', 0, 0, 0, '2026-02-01T00:00:00Z', NULL),
           (1, 's2', NULL, NULL, 'want', 0, 0, 1, NULL, NULL),
           (1, 's2:1:1', 's2', NULL, 'watched', 0, 0, 0, '2026-01-20T00:00:00Z', NULL),
           (1, 's3:1:1', 's3', NULL, 'watched', 0, 0, 0, '2026-01-25T00:00:00Z', NULL),
           (1, 's3:1:2', 's3', NULL, 'watched', 0, 0, 0, '2026-01-26T00:00:00Z', NULL),
           (2, 'p2m', NULL, 5.0, 'want', 1, 1, 1, '2026-03-01T00:00:00Z', 1),
           (2, 's2:1:1', 's2', NULL, 'watched', 0, 0, 0, '2026-03-05T00:00:00Z', NULL);

         INSERT INTO library_status_times (profile_id, id, changed_at) VALUES
           (1, 'm1', '2026-01-05T00:00:00Z'),
           (1, 'm2', '2026-01-09T00:00:00Z'),
           (1, 's1', '2026-01-08T00:00:00Z'),
           (2, 'p2m', '2026-03-09T00:00:00Z');

         INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at) VALUES
           (1, 'm1', 600.0, 3600.0, '2026-01-15T00:00:00Z'),
           (2, 'm1', 999.0, 3600.0, '2026-03-15T00:00:00Z');",
    )
    .unwrap();

    let all_counts = counts(&conn, 1, CatalogKind::All).unwrap();
    assert_eq!(all_counts.want, 2);
    assert_eq!(all_counts.watching, 2);
    assert_eq!(all_counts.paused, 0);
    assert_eq!(all_counts.watched, 0);
    assert_eq!(all_counts.dropped, 0);
    assert_eq!(all_counts.favorite, 2);
    assert_eq!(all_counts.recommended, 1);
    assert_eq!(all_counts.saved, 2);
    assert_eq!(all_counts.recent, 5);

    let movie_counts = counts(&conn, 1, CatalogKind::Movie).unwrap();
    assert_eq!(movie_counts.want, 1);
    assert_eq!(movie_counts.watching, 1);
    assert_eq!(movie_counts.recent, 2);

    let series_counts = counts(&conn, 1, CatalogKind::Series).unwrap();
    assert_eq!(series_counts.want, 1);
    assert_eq!(series_counts.watching, 1);
    assert_eq!(series_counts.recent, 3);

    let anime_counts = counts(&conn, 1, CatalogKind::Anime).unwrap();
    assert_eq!(anime_counts.want, 2);
    assert_eq!(anime_counts.recent, 2);

    let p2_counts = counts(&conn, 2, CatalogKind::All).unwrap();
    assert_eq!(p2_counts.want, 1);
    assert_eq!(p2_counts.recent, 2);

    let (recent_rows, has_next) = shelf_page(&conn, 1, Shelf::Recent, CatalogKind::All, LibrarySort::Recent, 1).unwrap();
    assert!(!has_next);
    let recent_ids: Vec<&str> = recent_rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(recent_ids, vec!["s1", "s3", "s2", "m1", "m2"]);
    assert_eq!(recent_rows[0].opened_at.as_deref(), Some("2026-02-01T00:00:00Z"));
    assert_eq!(recent_rows[0].last_opened_at.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert_eq!(recent_rows[1].status, None);
    assert_eq!(recent_rows[1].opened_at.as_deref(), Some("2026-01-26T00:00:00Z"));
    assert_eq!(recent_rows[1].last_opened_at, None);
    assert_eq!(
        recent_rows[3].resume.map(|pos| (pos.position_seconds, pos.duration_seconds)),
        Some((600.0, 3600.0))
    );

    let (want_recent, _) = shelf_page(&conn, 1, Shelf::Status(Status::Want), CatalogKind::All, LibrarySort::Recent, 1).unwrap();
    let want_recent_ids: Vec<&str> = want_recent.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(want_recent_ids, vec!["s2", "m2"]);
    assert_eq!(want_recent[0].opened_at.as_deref(), Some("2026-01-20T00:00:00Z"));
    assert_eq!(want_recent[0].last_opened_at, None);

    let (want_added, _) = shelf_page(&conn, 1, Shelf::Status(Status::Want), CatalogKind::All, LibrarySort::Added, 1).unwrap();
    let want_added_ids: Vec<&str> = want_added.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(want_added_ids, vec!["m2", "s2"]);
    assert_eq!(want_added[0].status_changed_at.as_deref(), Some("2026-01-09T00:00:00Z"));
    assert_eq!(want_added[1].status_changed_at, None);
    assert_eq!(want_added[1].opened_at.as_deref(), Some("2026-01-20T00:00:00Z"));

    let (want_title, _) = shelf_page(&conn, 1, Shelf::Status(Status::Want), CatalogKind::All, LibrarySort::Title, 1).unwrap();
    let want_title_ids: Vec<&str> = want_title.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(want_title_ids, vec!["m2", "s2"]);

    let (recent_title, _) = shelf_page(&conn, 1, Shelf::Recent, CatalogKind::All, LibrarySort::Title, 1).unwrap();
    let recent_title_ids: Vec<&str> = recent_title.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(recent_title_ids, vec!["m2", "m1", "s1", "s3", "s2"]);

    let (recent_newest, _) = shelf_page(&conn, 1, Shelf::Recent, CatalogKind::All, LibrarySort::Newest, 1).unwrap();
    let recent_newest_ids: Vec<&str> = recent_newest.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(recent_newest_ids, vec!["m2", "s3", "m1", "s1", "s2"]);

    let (recent_rating, _) = shelf_page(&conn, 1, Shelf::Recent, CatalogKind::All, LibrarySort::Rating, 1).unwrap();
    let recent_rating_ids: Vec<&str> = recent_rating.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(recent_rating_ids, vec!["s1", "m2", "m1", "s3", "s2"]);

    let (cont_rows, _) = continue_page(&conn, 1, CatalogKind::All, 1).unwrap();
    let cont_ids: Vec<&str> = cont_rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(cont_ids, vec!["s1", "m1"]);
    assert_eq!(
        cont_rows[1].resume.map(|pos| (pos.position_seconds, pos.duration_seconds)),
        Some((600.0, 3600.0))
    );
}
