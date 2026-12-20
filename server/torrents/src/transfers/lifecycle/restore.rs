use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;
use watchit_core::Db;

use super::Catalog;
use crate::bandwidth::Bandwidth;
use crate::search::Search;
use crate::transfers::model::Kind;
use crate::transfers::{self, Transfers};
use crate::{Settings, engine, locations, queue};

pub(super) async fn open(folder: &TempDir) -> Arc<Transfers> {
    let root = folder.path();
    let db = Db::open(&root.join("test.db")).unwrap();
    db.run_blocking(|conn| {
        transfers::create_tables(conn)?;
        locations::create_library_table(conn)?;
        queue::create_table(conn)
    })
    .unwrap();
    let settings = Settings::defaults(root.to_owned());
    let bandwidth = Bandwidth::new(&settings, false);
    let session = engine::start(root, None, root, bandwidth.limits()).await.unwrap();
    let search = Search::new(reqwest::Client::new(), Arc::new(Catalog));
    let transfers = Transfers::new(db, session, search, Arc::new(Catalog), engine::session_folder(root), settings, bandwidth);
    transfers.restore().await.unwrap();
    transfers
}

#[tokio::test]
async fn a_missing_public_file_can_resolve_while_other_downloads_are_available() {
    let folder = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce", listener.local_addr().unwrap());
    let file = bytes::Bytes::from(format!(
        "d8:announce{}:{}4:infod6:lengthi1e4:name5:a.mp412:piece lengthi16384e6:pieces20:01234567890123456789ee",
        url.len(),
        url
    ));
    let transfers = open(&folder).await;
    let pending = transfers.add_torrent_bytes(file.clone(), None, Kind::Download, false).await.unwrap();
    let healthy = transfers.add_torrent_bytes(super::FILE, None, Kind::Download, false).await.unwrap();
    transfers.session.stop().await;
    drop(transfers);
    std::fs::remove_file(engine::session_folder(folder.path()).join(format!("{}.torrent", pending.id))).unwrap();
    let transfers = tokio::time::timeout(Duration::from_secs(3), open(&folder)).await.unwrap();
    let _connection = tokio::time::timeout(Duration::from_secs(3), listener.accept()).await.unwrap().unwrap();
    transfers.wait_for_metadata(&healthy.id, Duration::from_secs(1)).await.unwrap();
    transfers.add_torrent_bytes(file, None, Kind::Download, false).await.unwrap();
    transfers.wait_for_metadata(&pending.id, Duration::from_secs(1)).await.unwrap();
    transfers.session.stop().await;
}

#[tokio::test]
async fn paused_download_with_missing_metadata_waits_for_resume_before_contacting_tracker() {
    use crate::transfers::control::Change;

    let folder = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let transfers = open(&folder).await;
    let id = super::pending_magnet(&transfers, &listener).await;
    let (announce, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let app = axum::Router::new().route("/announce", axum::routing::get(move || {
        announce.send(()).unwrap();
        async { "d8:intervali3600e5:peers0:e" }
    }));
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    let pause = |paused| Change { paused: Some(paused), kind: None, notify_when_ready: None, queue_position: None };
    tokio::time::timeout(Duration::from_secs(3), requests.recv()).await.unwrap().unwrap();
    transfers.change(&id, pause(true)).await.unwrap();
    transfers.session.stop().await;
    drop(transfers);
    let transfers = open(&folder).await;
    assert_eq!(transfers.transfer(&id).unwrap().state, super::State::Paused);
    assert!(tokio::time::timeout(Duration::from_millis(300), requests.recv()).await.is_err());
    transfers.change(&id, pause(false)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), requests.recv()).await.unwrap().unwrap();
    server.abort();
    transfers.remove(&id, false).await.unwrap();
    transfers.session.stop().await;
}

#[tokio::test]
async fn missing_private_metadata_is_isolated_until_the_original_file_is_readded() {
    let folder = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce", listener.local_addr().unwrap());
    let file = |name: &str| {
        format!(
            "d8:announce{}:{}4:infod6:lengthi1e4:name{}:{}12:piece lengthi16384e6:pieces20:012345678901234567897:privatei1eee",
            url.len(),
            url,
            name.len(),
            name
        )
        .into()
    };
    let transfers = open(&folder).await;
    let missing = transfers.add_torrent_bytes(file("lost.mp4"), None, Kind::Download, false).await.unwrap();
    let healthy = transfers.add_torrent_bytes(file("valid.mp4"), None, Kind::Download, false).await.unwrap();
    let legacy = transfers
        .add_torrent_bytes(file("legacy.mp4"), None, Kind::Download, false)
        .await
        .unwrap();
    let stale_trackers = serde_json::to_string(&[format!("{url}/extra")]).unwrap();
    transfers
        .db
        .run_blocking(|conn| {
            conn.execute("ALTER TABLE transfers DROP COLUMN isolated", [])?;
            conn.execute("UPDATE transfers SET trackers = ?1 WHERE info_hash != ?2", [&stale_trackers, &missing.id])?;
            Ok(())
        })
        .unwrap();
    let original = transfers.settings().torrents_folder();
    transfers.session.stop().await;
    drop(transfers);
    std::fs::write(original.join("valid.mp4"), b"a").unwrap();
    for id in [&missing.id, &legacy.id] {
        std::fs::remove_file(engine::session_folder(folder.path()).join(format!("{id}.torrent"))).unwrap();
    }
    let transfers = tokio::time::timeout(Duration::from_secs(3), open(&folder)).await.unwrap();
    let handle = transfers.wait_for_metadata(&healthy.id, Duration::from_secs(1)).await.unwrap();
    assert_eq!(std::fs::read(handle.output_folder().join("valid.mp4")).unwrap(), b"a");
    assert_eq!(
        handle.shared().trackers.iter().map(|source| source.as_str()).collect::<Vec<_>>(),
        [url.as_str()]
    );
    for id in [&missing.id, &legacy.id] {
        let error = transfers.wait_for_metadata(id, Duration::from_secs(1)).await.err().unwrap();
        assert_eq!(error.status, axum::http::StatusCode::BAD_GATEWAY);
    }
    let added = transfers.add_torrent_bytes(file("lost.mp4"), None, Kind::Download, false).await.unwrap();
    assert_eq!(added.id, missing.id);
    transfers.wait_for_metadata(&missing.id, Duration::from_secs(1)).await.unwrap();
    transfers.session.stop().await;
}
