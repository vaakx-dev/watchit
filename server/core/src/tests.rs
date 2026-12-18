use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use serde_json::json;
use tokio::sync::Notify;

use crate::{Db, Paths, Singleflight, StreamTokens, etag_matches, json_cached};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("watchit-core-{name}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[tokio::test]
async fn db_wal_mode_and_checkpoint_succeed() {
    let dir = temp_dir("db");
    let db = Db::open(&dir.join("watchit.sqlite")).unwrap();
    let mode: String = db
        .run(|conn| Ok(conn.query_row("PRAGMA journal_mode;", [], |row| row.get(0))?))
        .await
        .unwrap();
    assert_eq!(mode.to_lowercase(), "wal");
    let analysis_limit: i64 = db
        .run(|conn| Ok(conn.query_row("PRAGMA analysis_limit;", [], |row| row.get(0))?))
        .await
        .unwrap();
    assert_eq!(analysis_limit, 400);
    db.run(|conn| {
        conn.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, category TEXT);
             CREATE INDEX items_category ON items(category);
             INSERT INTO items VALUES (1, 'a'), (2, 'b'), (3, 'a');",
        )?;
        Ok(())
    })
    .await
    .unwrap();
    db.checkpoint().await.unwrap();
    let stats_rows: i64 = db
        .run(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'items'", [], |row| row.get(0))?))
        .await
        .unwrap();
    assert!(stats_rows >= 1);
    let count: i64 = db
        .run(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM items", [], |row| row.get(0))?))
        .await
        .unwrap();
    assert_eq!(count, 3);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stream_tokens_enforce_prefix_boundary_and_reject_tampering() {
    let dir = temp_dir("tokens");
    let paths = Paths::new(dir.clone()).unwrap();
    let tokens = StreamTokens::load(&paths).unwrap();
    let token = tokens.mint(7, "/api/streams/1");

    assert_eq!(tokens.verify(&token, "/api/streams/1"), Some(7));
    assert_eq!(tokens.verify(&token, "/api/streams/1/index.m3u8"), Some(7));
    assert_eq!(tokens.verify(&token, "/api/streams/10"), None);
    assert_eq!(tokens.verify(&token, "/api/other"), None);

    let (claims, signature) = token.split_once('.').unwrap();
    let mut tampered = signature.to_owned();
    let replacement = if tampered.ends_with('a') { 'b' } else { 'a' };
    tampered.pop();
    tampered.push(replacement);
    assert_eq!(tokens.verify(&format!("{claims}.{tampered}"), "/api/streams/1"), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn singleflight_coalesces_concurrent_calls_and_runs_again_after_completion() {
    let flights = Arc::new(Singleflight::<String, usize>::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(Notify::new());
    let started = Arc::new(Notify::new());

    let mut handles = Vec::new();
    for _ in 0..8 {
        let flights = flights.clone();
        let calls = calls.clone();
        let entered = entered.clone();
        let gate = gate.clone();
        let started = started.clone();
        handles.push(tokio::spawn(async move {
            entered.fetch_add(1, Ordering::SeqCst);
            flights
                .run("same-key".to_owned(), || async move {
                    let count = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    started.notify_one();
                    gate.notified().await;
                    count
                })
                .await
        }));
    }

    started.notified().await;
    while entered.load(Ordering::SeqCst) < 8 {
        tokio::task::yield_now().await;
    }
    tokio::task::yield_now().await;
    gate.notify_waiters();

    for handle in handles {
        assert_eq!(handle.await.unwrap(), 1);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let second = flights
        .run("same-key".to_owned(), || async {
            calls.fetch_add(1, Ordering::SeqCst) + 1
        })
        .await;
    assert_eq!(second, 2);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn singleflight_recovers_when_leader_is_cancelled() {
    let flights = Arc::new(Singleflight::<&'static str, &'static str>::new());
    let entered = Arc::new(Notify::new());
    let follower_entered = Arc::new(AtomicUsize::new(0));
    let block = Arc::new(Notify::new());

    let leader = tokio::spawn({
        let flights = flights.clone();
        let entered = entered.clone();
        let block = block.clone();
        async move {
            flights
                .run("k", || async move {
                    entered.notify_one();
                    block.notified().await;
                    "leader"
                })
                .await
        }
    });

    entered.notified().await;

    let follower = tokio::spawn({
        let flights = flights.clone();
        let follower_entered = follower_entered.clone();
        async move {
            follower_entered.fetch_add(1, Ordering::SeqCst);
            flights.run("k", || async { "follower" }).await
        }
    });

    while follower_entered.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    tokio::task::yield_now().await;
    leader.abort();
    let _ = leader.await;

    assert_eq!(follower.await.unwrap(), "follower");
}

#[test]
fn etag_matches_supports_strong_weak_lists_and_wildcard() {
    let make = |value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, HeaderValue::from_str(value).unwrap());
        headers
    };

    assert!(etag_matches(&make("\"abc\""), "\"abc\""));
    assert!(etag_matches(&make("W/\"abc\""), "\"abc\""));
    assert!(etag_matches(&make("\"other\", W/\"abc\", \"z\""), "\"abc\""));
    assert!(etag_matches(&make("*"), "\"abc\""));
    assert!(!etag_matches(&make("\"xyz\""), "\"abc\""));
    assert!(!etag_matches(&HeaderMap::new(), "\"abc\""));
}

#[test]
fn json_cached_returns_etag_and_304_on_matching_if_none_match() {
    let payload = json!({ "items": [1, 2, 3] });
    let first = json_cached(&HeaderMap::new(), &payload).unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, no-cache"
    );
    let etag = first.headers().get(header::ETAG).unwrap().to_str().unwrap().to_owned();

    let mut conditional = HeaderMap::new();
    conditional.insert(header::IF_NONE_MATCH, HeaderValue::from_str(&format!("W/{etag}")).unwrap());
    let not_modified = json_cached(&conditional, &payload).unwrap();
    assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(not_modified.headers().get(header::ETAG).unwrap(), etag.as_str());

    let changed = json_cached(&conditional, &json!({ "items": [1, 2, 4] })).unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    assert_ne!(changed.headers().get(header::ETAG).unwrap(), etag.as_str());
}
