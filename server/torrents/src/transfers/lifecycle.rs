mod diagnostics;
mod follow;
mod metadata;
mod recovery;
mod replacement;
mod restore;
mod scheduling;
mod tracker;

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use bytes::Bytes;
use librqbit::{Session, SessionOptions};
use tempfile::TempDir;
use watchit_core::Db;

use super::model::{Kind, State};
use super::{Bandwidth, Search, Settings, Titles, Transfers};
use crate::{TitleName, engine, queue};

struct Catalog;

#[async_trait::async_trait]
impl Titles for Catalog {
    async fn runtime_minutes(&self, _: &str) -> Option<u32> {
        None
    }

    async fn season_episodes(&self, _: &str, _: u32) -> Vec<u32> {
        Vec::new()
    }

    async fn name(&self, _: &str) -> Option<TitleName> {
        None
    }
}

async fn setup(folder: &TempDir) -> Arc<Transfers> {
    let db = Db::open(&folder.path().join("test.db")).unwrap();
    db.run_blocking(|conn| {
        super::create_tables(conn)?;
        queue::create_table(conn)
    })
    .unwrap();
    let settings = Settings::defaults(folder.path().to_owned());
    let bandwidth = Bandwidth::new(&settings, false);
    let session = Session::new_with_opts(
        folder.path().to_owned(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let offline = reqwest::Proxy::all("http://127.0.0.1:0").unwrap();
    let search = Search::new(reqwest::Client::builder().proxy(offline).build().unwrap(), Arc::new(Catalog));
    Transfers::new(db, session, search, Arc::new(Catalog), folder.path().to_owned(), settings, bandwidth)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_storage_reports_an_error_and_accepts_a_later_upload() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let output = transfers.settings().torrents_folder();
    std::fs::write(&output, b"occupied").unwrap();
    assert!(transfers.add_torrent_bytes(FILE, None, Kind::Download, false).await.is_err());
    assert_eq!(transfers.all()[0].state, State::Error);
    std::fs::remove_file(output).unwrap();
    let upload = transfers.add_torrent_bytes(FILE, None, Kind::Download, false).await.unwrap();
    assert!(upload.error.is_none());
    transfers.ready_handle(&upload.id).await.unwrap();
    transfers.session.stop().await;
}

const FILE: Bytes = Bytes::from_static(b"d4:infod6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");

async fn pending_magnet(transfers: &Arc<Transfers>, tracker: &tokio::net::TcpListener) -> String {
    let (hash, _) = engine::parse_torrent_bytes(&transfers.session, FILE).await.unwrap();
    let address = tracker.local_addr().unwrap();
    let uri = format!("magnet:?xt=urn:btih:{hash}&tr=http://{address}/announce");
    transfers.add_magnet(&uri, None, Kind::Download, false).await.unwrap();
    hash
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upload_completes_a_pending_magnet() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = pending_magnet(&transfers, &tracker).await;
    let uploaded = transfers.add_torrent_bytes(FILE, None, Kind::Download, false).await.unwrap();
    assert_eq!(uploaded.info_hash, hash);
    assert_eq!(uploaded.files.len(), 1);
    transfers.ready_handle(&hash).await.unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removal_interrupts_waiters_without_penalizing_the_source() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = pending_magnet(&transfers, &tracker).await;
    let waiting = transfers.ready_handle(&hash);
    tokio::pin!(waiting);
    assert!(futures::poll!(&mut waiting).is_pending());
    transfers.remove(&hash, false).await.unwrap();
    let result = tokio::time::timeout(Duration::from_secs(1), waiting).await.unwrap();
    assert_eq!(result.err().unwrap().status, StatusCode::NOT_FOUND);
    assert!(!transfers.search.is_failed(&hash));
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crashed_viewer_cannot_keep_an_idle_stream_forever() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let pick = super::Pick::files_or("tt1234567", None, super::Choice::Main);
    let transfer = transfers.acquire_stream(&"b".repeat(40), pick, "gone".into(), false).await.unwrap();
    transfers.reconcile(Default::default(), transfer.added_at + 4 * 60).await;
    assert!(transfers.transfer(&transfer.id).is_some());
    transfers.reconcile(Default::default(), transfer.added_at + 6 * 60).await;
    assert!(transfers.transfer(&transfer.id).is_none());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn long_playback_survives_a_shared_viewer_crash_and_reader_outlives_renewals() {
    use tokio::io::AsyncReadExt;

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let bytes = Bytes::from_static(
        b"d4:infod6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x727:privatei1eee",
    );
    let (hash, _) = engine::parse_torrent_bytes(&transfers.session, bytes.clone()).await.unwrap();
    let output = transfers.settings().torrents_folder().join(&hash);
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("clip.mp4"), b"x").unwrap();
    let upload = transfers.add_torrent_bytes(bytes, None, Kind::Stream, false).await.unwrap();
    transfers.ready_handle(&hash).await.unwrap().wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    transfers.hold_stream(&hash, "gone".into(), upload.added_at).await.unwrap();
    for minute in 0..=420 {
        let time = upload.added_at + minute * 60;
        transfers.hold_stream(&hash, "watching".into(), time).await.unwrap();
        if minute % 60 == 0 {
            transfers.reconcile(Default::default(), time).await;
            assert!(!transfers.evict_for_clean(&hash, &Default::default()).await.unwrap());
        }
    }
    transfers.release_stream(&hash, "watching").await.unwrap();
    assert!(!transfers.entries()[&hash].has_leases());
    transfers.hold_stream(&hash, "watching".into(), upload.added_at + 7 * 3600).await.unwrap();
    let mut opened = transfers.open_file(&hash, 0).await.unwrap();
    transfers.reconcile(Default::default(), upload.added_at + 8 * 3600).await;
    assert!(!transfers.evict_for_clean(&hash, &Default::default()).await.unwrap());
    assert_eq!(opened.reader.read_u8().await.unwrap(), b'x');
    drop(opened);
    assert!(transfers.evict_for_clean(&hash, &Default::default()).await.unwrap());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn releasing_a_stream_only_cancels_the_last_unprotected_acquisition() {
    use super::control::Change;
    use super::{Choice, Pick};

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let hash = "a".repeat(40);
    let pick = Pick::files_or("tt1234567", None, Choice::Main);
    transfers.acquire_stream(&hash, pick.clone(), "one".into(), false).await.unwrap();
    transfers.acquire_stream(&hash, pick.clone(), "two".into(), false).await.unwrap();
    transfers.release_stream(&hash, "one").await.unwrap();
    transfers.release_stream(&hash, "one").await.unwrap();
    assert_eq!(transfers.transfer(&hash).unwrap().kind, Kind::Stream);
    transfers.release_stream(&hash, "two").await.unwrap();
    assert!(transfers.transfer(&hash).is_none());
    transfers.acquire_stream(&hash, pick.clone(), "pinned".into(), false).await.unwrap();
    transfers.set_pinned(&hash, true).await.unwrap();
    transfers.release_stream(&hash, "pinned").await.unwrap();
    assert!(transfers.transfer(&hash).unwrap().pinned);
    transfers.hold_stream(&hash, "lost".into(), 0).await.unwrap();
    transfers.reconcile(Default::default(), 3600).await;
    assert!(transfers.transfer(&hash).unwrap().pinned);
    transfers.acquire_stream(&hash, pick, "saved".into(), false).await.unwrap();
    transfers.set_pinned(&hash, false).await.unwrap();
    let change = Change {
        kind: Some(Kind::Download),
        paused: None,
        notify_when_ready: None,
        queue_position: None,
    };
    transfers.hold_stream(&hash, "second".into(), 0).await.unwrap();
    transfers.change(&hash, change).await.unwrap();
    transfers.release_stream(&hash, "saved").await.unwrap();
    transfers.reconcile(Default::default(), 3600).await;
    assert_eq!(transfers.transfer(&hash).unwrap().kind, Kind::Download);
    transfers.remove(&hash, false).await.unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prebuffer_switches_sources_on_a_late_engine_error() {
    use super::prebuffer::PrebufferState;

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let title = "tt1234567";
    let second = Bytes::from_static(b"d4:infod6:lengthi1e4:name8:next.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");
    for raw in [FILE, second] {
        let upload = transfers.add_torrent_bytes(raw, Some(title.into()), Kind::Download, false).await.unwrap();
        transfers.ready_handle(&upload.id).await.unwrap().wait_until_initialized().await.unwrap();
    }
    transfers.refresh_engine().await;
    let files = crate::library::local_files(&transfers, title);
    let first_hash = &files[0].info_hash;
    let next_hash = &files[1].info_hash;
    transfers.start_prebuffer(title, Default::default()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !transfers.prebuffers.contains_hash(first_hash) {
            transfers.wake.notified().await;
        }
        let mut failed = transfers.ready_handle(first_hash).await.unwrap().stats();
        failed.state = librqbit::TorrentStatsState::Error;
        failed.error = Some("Data unavailable".into());
        transfers.entries().get_mut(first_hash).unwrap().engine.as_mut().unwrap().stats = Arc::new(failed);
        transfers.emit_changes();
        while !transfers.prebuffers.contains_hash(next_hash) {
            transfers.wake.notified().await;
        }
    })
    .await
    .unwrap();
    let status = transfers.prebuffer_status(title).unwrap();
    assert_eq!(status.state, PrebufferState::Buffering);
    assert_eq!(status.source.unwrap().info_hash, *next_hash);
    transfers.cancel_prebuffer(title).await.unwrap();
    assert_eq!(transfers.prebuffer_status(title).unwrap().state, PrebufferState::Idle);
    assert_eq!(transfers.all().len(), 2);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_delete_keeps_the_transfer_available_for_retry() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let uploaded = transfers.add_torrent_bytes(FILE, None, Kind::Download, false).await.unwrap();
    transfers
        .db
        .run_blocking(|conn| {
            conn.execute_batch("CREATE TRIGGER blocked BEFORE DELETE ON transfers BEGIN SELECT RAISE(ABORT, 'busy'); END;")?;
            Ok(())
        })
        .unwrap();
    assert!(transfers.remove(&uploaded.id, false).await.is_err());
    assert!(transfers.transfer(&uploaded.id).is_some());
    transfers
        .db
        .run_blocking(|conn| {
            conn.execute_batch("DROP TRIGGER blocked;")?;
            Ok(())
        })
        .unwrap();
    transfers.remove(&uploaded.id, false).await.unwrap();
    assert!(transfers.transfer(&uploaded.id).is_none());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn engine_cleanup_failure_still_announces_a_committed_removal() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let uploaded = transfers.add_torrent_bytes(FILE, None, Kind::Download, false).await.unwrap();
    let handle = transfers.ready_handle(&uploaded.id).await.unwrap();
    transfers.session.delete(handle.id().into(), false).await.unwrap();
    let mut events = transfers.subscribe();
    assert!(transfers.remove(&uploaded.id, true).await.is_err());
    assert!(matches!(events.try_recv(), Ok(super::TransferEvent::Removed { id }) if id == uploaded.id));
    assert!(transfers.transfer(&uploaded.id).is_none());
    transfers.session.stop().await;
}
