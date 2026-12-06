use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;

use crate::cache::clean_temp_files;
use crate::key::ImageKey;
use crate::records;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("watchit-artwork-{name}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    records::create(&conn).unwrap();
    conn
}

#[test]
fn clean_temp_files_removes_only_tmp_entries() {
    let dir = temp_dir("tmp");
    let keep = dir.join("abc123");
    let stale_tmp = dir.join("abc123.1.0.tmp");
    let other_tmp = dir.join("other.tmp");
    std::fs::write(&keep, b"webp").unwrap();
    std::fs::write(&stale_tmp, b"partial").unwrap();
    std::fs::write(&other_tmp, b"partial").unwrap();

    clean_temp_files(&dir);

    assert!(keep.exists());
    assert!(!stale_tmp.exists());
    assert!(!other_tmp.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn least_recent_orders_by_access_time_and_tracks_usage() {
    let conn = memory_db();
    let first = ImageKey::for_source("https://images.metahub.space/poster/small/tt0000001/img").unwrap().0;
    let second = ImageKey::for_source("https://images.metahub.space/poster/small/tt0000002/img").unwrap().0;
    let third = ImageKey::for_source("https://images.metahub.space/poster/small/tt0000003/img").unwrap().0;
    records::register(
        &conn,
        &[
            (first.clone(), "https://images.metahub.space/poster/small/tt0000001/img".into()),
            (second.clone(), "https://images.metahub.space/poster/small/tt0000002/img".into()),
            (third.clone(), "https://images.metahub.space/poster/small/tt0000003/img".into()),
        ],
    )
    .unwrap();

    records::stored(&conn, &first, 1000, 100, 300).unwrap();
    records::stored(&conn, &second, 2000, 100, 100).unwrap();
    records::stored(&conn, &third, 3000, 100, 200).unwrap();

    assert_eq!(records::usage(&conn).unwrap(), (3, 6000));
    let lru = records::least_recent(&conn, 10).unwrap();
    assert_eq!(lru, vec![(second.clone(), 2000), (third.clone(), 3000), (first.clone(), 1000)]);

    records::clear(&conn, &[second]).unwrap();
    assert_eq!(records::usage(&conn).unwrap(), (2, 4000));
    let lru = records::least_recent(&conn, 10).unwrap();
    assert_eq!(lru, vec![(third, 3000), (first, 1000)]);
}
