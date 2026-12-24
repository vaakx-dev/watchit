use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::{Duration, Instant, timeout},
};
use watchit_core::Db;

use super::{Catalog, Kind, State, setup};
use crate::bandwidth::Bandwidth;
use crate::engine::{self, Discovery, Trackers};
use crate::search::Search;
use crate::transfers::control::Change;
use crate::transfers::{Choice, Pick, Transfers};
use crate::{Settings, locations, queue};

const PUBLIC_INFO: &[u8] =
    b"d6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x72e";
const PRIVATE_INFO: &[u8] =
    b"d6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x727:privatei1ee";

async fn announce(listener: &TcpListener) -> TcpStream {
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while let Ok(byte) = stream.read_u8().await {
            request.push(byte);
            if request.ends_with(b"\r\n\r\n") || request.len() > 8192 {
                break;
            }
        }
        if request.starts_with(b"GET /announce?") {
            return stream;
        }
    }
}

async fn setup_with_discovery(folder: &tempfile::TempDir, discovery: Discovery, max_active: u32) -> Arc<Transfers> {
    let root = folder.path();
    let db = Db::open(&root.join("test.db")).unwrap();
    db.run_blocking(|conn| {
        crate::transfers::create_tables(conn)?;
        locations::create_library_table(conn)?;
        queue::create_table(conn)
    })
    .unwrap();
    let mut settings = Settings::defaults(root.to_owned());
    settings.max_active = max_active;
    let bandwidth = Bandwidth::new(&settings, false);
    let session = engine::start(root, None, root, bandwidth.limits()).await.unwrap();
    let offline = reqwest::Proxy::all("http://127.0.0.1:0").unwrap();
    let search = Search::new(reqwest::Client::builder().proxy(offline).build().unwrap(), Arc::new(Catalog));
    let transfers = Transfers::new_with_discovery(
        db,
        session,
        search,
        Arc::new(Catalog),
        engine::session_folder(root),
        settings,
        bandwidth,
        discovery,
    );
    transfers.restore().await.unwrap();
    transfers
}

async fn info_hash_of(session: &Arc<librqbit::Session>, info: &[u8]) -> String {
    let torrent = [b"d4:info".as_slice(), info, b"e"].concat();
    let (hash, _) = engine::parse_torrent_bytes(session, torrent.into()).await.unwrap();
    hash
}

fn peer_reply(seed: &TcpListener, interval: u32) -> Vec<u8> {
    let header = format!("d8:intervali{interval}e12:min intervali1e5:peers6:");
    [
        header.as_bytes(),
        &[127, 0, 0, 1],
        &seed.local_addr().unwrap().port().to_be_bytes(),
        b"e",
    ]
    .concat()
}

fn empty_reply(interval: u32) -> Vec<u8> {
    format!("d8:intervali{interval}e12:min intervali1e5:peers0:e").into_bytes()
}

async fn write_http_ok(mut stream: TcpStream, body: &[u8]) {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(headers.as_bytes()).await;
    let _ = stream.write_all(body).await;
}

fn spawn_synthetic_peer(listener: TcpListener, info: &'static [u8]) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            tokio::spawn(async move {
                let mut handshake = [0u8; 68];
                if stream.read_exact(&mut handshake).await.is_err() || !handshake.starts_with(b"\x13BitTorrent protocol") {
                    return;
                }
                handshake[48..].fill(b'P');
                if stream.write_all(&handshake).await.is_err() {
                    return;
                }
                let hello = format!("\x14\x00d1:md11:ut_metadatai3ee13:metadata_sizei{}ee", info.len());
                if stream.write_u32(hello.len() as u32).await.is_err() || stream.write_all(hello.as_bytes()).await.is_err() {
                    return;
                }
                if stream.write_all(b"\x00\x00\x00\x02\x05\x80\x00\x00\x00\x01\x01").await.is_err() {
                    return;
                }
                loop {
                    let Ok(length) = stream.read_u32().await else { break };
                    if length == 0 {
                        continue;
                    }
                    let mut message = vec![0u8; length as usize];
                    if stream.read_exact(&mut message).await.is_err() {
                        break;
                    }
                    if message.starts_with(b"\x14\x03") {
                        let header = format!("\x14\x03d8:msg_typei1e5:piecei0e10:total_sizei{}ee", info.len());
                        let _ = stream.write_u32((header.len() + info.len()) as u32).await;
                        let _ = stream.write_all(header.as_bytes()).await;
                        let _ = stream.write_all(info).await;
                    } else if message.first() == Some(&6) {
                        let _ = stream.write_all(b"\x00\x00\x00\x0a\x07\x00\x00\x00\x00\x00\x00\x00\x00x").await;
                    }
                }
            });
        }
    })
}

async fn wait_for_first_bytes(transfers: &Arc<Transfers>, hash: &str, limit: Duration) -> Duration {
    let started = Instant::now();
    let handle = transfers.wait_for_metadata(hash, limit).await.unwrap();
    timeout(limit.saturating_sub(started.elapsed()), handle.wait_until_completed())
        .await
        .unwrap()
        .unwrap();
    assert!(handle.stats().progress_bytes > 0);
    started.elapsed()
}

async fn wait_for_state(transfers: &Arc<Transfers>, hash: &str, expected: State, limit: Duration) {
    timeout(limit, async {
        loop {
            if transfers.transfer(hash).is_some_and(|transfer| transfer.state == expected) {
                return;
            }
            let notified = transfers.resolved.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if transfers.transfer(hash).is_some_and(|transfer| transfer.state == expected) {
                return;
            }
            let _ = timeout(Duration::from_millis(25), notified).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_an_unresolved_magnet_honors_retry_after() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = "a".repeat(40);
    let uri = format!(
        "magnet:?xt=urn:btih:{hash}&tr=http://{}/announce&tr=http://{}/announce",
        tracker.local_addr().unwrap(),
        other.local_addr().unwrap()
    );
    transfers.add_magnet(&uri, None, Kind::Download, false).await.unwrap();
    let wait = Duration::from_secs(4);
    let mut first = timeout(wait, announce(&tracker)).await.unwrap();
    let pending = timeout(wait, announce(&other)).await.unwrap();
    first
        .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    timeout(wait, first.read_to_end(&mut Vec::new())).await.unwrap().unwrap();
    for paused in [true, false] {
        let change = Change {
            paused: Some(paused),
            kind: None,
            notify_when_ready: None,
            queue_position: None,
        };
        transfers.change(&hash, change).await.unwrap();
    }
    drop(pending);
    let _resumed = timeout(wait, announce(&other)).await.unwrap();
    assert!(timeout(Duration::from_millis(500), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trackerless_public_catalog_download_recovers_via_fallback_and_delivers_bytes() {
    let folder = tempfile::tempdir().unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let reply = peer_reply(&seed, 1800);
    let fallback_url = format!("http://{}/announce", fallback.local_addr().unwrap());
    let peer_task = spawn_synthetic_peer(seed, PUBLIC_INFO);
    let tracker_task = tokio::spawn(async move {
        loop {
            let stream = announce(&fallback).await;
            write_http_ok(stream, &reply).await;
        }
    });
    let discovery = Discovery {
        fallback_trackers: vec![fallback_url],
        metadata_timeout: Duration::from_secs(5),
    };
    let transfers = setup_with_discovery(&folder, discovery, 2).await;
    let hash = info_hash_of(&transfers.session, PUBLIC_INFO).await;
    let (stop, stopping) = oneshot::channel();
    let scheduler = tokio::spawn({
        let transfers = Arc::clone(&transfers);
        async move {
            transfers.run_scheduler(async move { let _ = stopping.await; }).await;
        }
    });

    let pick = Pick::files_or("tt1234567", None, Choice::All);
    transfers.add(&hash, pick, Kind::Download, false).await.unwrap();
    let time_to_first_bytes = wait_for_first_bytes(&transfers, &hash, Duration::from_secs(5)).await;
    assert!(time_to_first_bytes < Duration::from_secs(5));

    let _ = stop.send(());
    let _ = scheduler.await;
    tracker_task.abort();
    peer_task.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unreachable_metadata_fails_within_bound_and_actionable_retry_delivers_bytes() {
    let folder = tempfile::tempdir().unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let available = Arc::new(AtomicBool::new(false));
    let fallback_url = format!("http://{}/announce", fallback.local_addr().unwrap());
    let with_peer = peer_reply(&seed, 1800);
    let empty = empty_reply(1800);
    let peer_task = spawn_synthetic_peer(seed, PUBLIC_INFO);
    let tracker_task = tokio::spawn({
        let available = Arc::clone(&available);
        async move {
            loop {
                let stream = announce(&fallback).await;
                if available.load(Ordering::SeqCst) {
                    write_http_ok(stream, &with_peer).await;
                } else {
                    write_http_ok(stream, &empty).await;
                }
            }
        }
    });
    let discovery = Discovery {
        fallback_trackers: vec![fallback_url],
        metadata_timeout: Duration::from_millis(800),
    };
    let transfers = setup_with_discovery(&folder, discovery, 2).await;
    let hash = info_hash_of(&transfers.session, PUBLIC_INFO).await;
    let (stop, stopping) = oneshot::channel();
    let scheduler = tokio::spawn({
        let transfers = Arc::clone(&transfers);
        async move {
            transfers.run_scheduler(async move { let _ = stopping.await; }).await;
        }
    });

    let pick = Pick::files_or("tt1234567", None, Choice::All);
    transfers.add(&hash, pick, Kind::Download, false).await.unwrap();
    wait_for_state(&transfers, &hash, State::Error, Duration::from_secs(4)).await;
    let failed = transfers.transfer(&hash).unwrap();
    assert!(failed.error.as_deref().is_some_and(|message| message.contains("Retry")));
    assert!(transfers.search.is_failed(&hash));

    available.store(true, Ordering::SeqCst);
    transfers
        .change(
            &hash,
            Change {
                paused: Some(false),
                kind: None,
                notify_when_ready: None,
                queue_position: None,
            },
        )
        .await
        .unwrap();
    let recovery_time_to_first_bytes = wait_for_first_bytes(&transfers, &hash, Duration::from_secs(5)).await;
    assert!(recovery_time_to_first_bytes < Duration::from_secs(5));
    assert!(!transfers.search.is_failed(&hash));

    let _ = stop.send(());
    let _ = scheduler.await;
    tracker_task.abort();
    peer_task.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_stalled_public_catalog_item_recovers_on_restart_while_unknown_magnet_stays_private() {
    let folder = tempfile::tempdir().unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fallback_url = format!("http://{}/announce", fallback.local_addr().unwrap());
    let reply = peer_reply(&seed, 1800);
    let peer_task = spawn_synthetic_peer(seed, PUBLIC_INFO);

    let initial = setup_with_discovery(
        &folder,
        Discovery {
            fallback_trackers: Vec::new(),
            metadata_timeout: Duration::from_secs(5),
        },
        2,
    )
    .await;
    let public_hash = info_hash_of(&initial.session, PUBLIC_INFO).await;
    let unknown_hash = "b".repeat(40);
    let now = crate::transfers::now();
    let public_picks = serde_json::to_string(&[Pick::files_or("tt1234567", None, Choice::All)]).unwrap();
    let unknown_picks = serde_json::to_string(&[Pick::files_or(&format!("magnet:{unknown_hash}"), None, Choice::All)]).unwrap();
    let legacy_magnet = serde_json::to_string(&Trackers::Magnet(Vec::new())).unwrap();
    let download_dir = initial.settings().torrents_folder().to_string_lossy().into_owned();
    initial
        .db
        .run_blocking(move |conn| {
            for (hash, title_id, picks) in [
                (&public_hash, "tt1234567", &public_picks),
                (&unknown_hash, &format!("magnet:{unknown_hash}"), &unknown_picks),
            ] {
                conn.execute(
                    "INSERT INTO transfers (info_hash, name, title_id, kind, paused, added_at, last_used_at, uploaded_bytes, seeded_seconds, trackers, error, picks, download_dir, notify_when_ready, isolated)
                     VALUES (?1, ?1, ?2, 'download', 0, ?3, ?3, 0, 0, ?4, NULL, ?5, ?6, 0, 1)",
                    rusqlite::params![hash, title_id, now, legacy_magnet, picks, download_dir],
                )?;
            }
            Ok(())
        })
        .unwrap();
    let public_hash = info_hash_of(&initial.session, PUBLIC_INFO).await;
    let unknown_hash = "b".repeat(40);
    initial.session.stop().await;
    drop(initial);

    let leaked_unknown = Arc::new(AtomicBool::new(false));
    let tracker_task = tokio::spawn({
        let leaked_unknown = Arc::clone(&leaked_unknown);
        async move {
            loop {
                let (mut stream, _) = fallback.accept().await.unwrap();
                let mut request = Vec::new();
                while let Ok(byte) = stream.read_u8().await {
                    request.push(byte);
                    if request.ends_with(b"\r\n\r\n") || request.len() > 8192 {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&request);
                if text.contains("%BB%BB%BB") || text.contains("%bb%bb%bb") {
                    leaked_unknown.store(true, Ordering::SeqCst);
                }
                if request.starts_with(b"GET /announce?") {
                    write_http_ok(stream, &reply).await;
                }
            }
        }
    });

    let restarted = setup_with_discovery(
        &folder,
        Discovery {
            fallback_trackers: vec![fallback_url],
            metadata_timeout: Duration::from_secs(2),
        },
        2,
    )
    .await;
    let (stop, stopping) = oneshot::channel();
    let scheduler = tokio::spawn({
        let transfers = Arc::clone(&restarted);
        async move {
            transfers.run_scheduler(async move { let _ = stopping.await; }).await;
        }
    });

    let restart_time_to_first_bytes = wait_for_first_bytes(&restarted, &public_hash, Duration::from_secs(5)).await;
    assert!(restart_time_to_first_bytes < Duration::from_secs(5));
    wait_for_state(&restarted, &unknown_hash, State::Error, Duration::from_secs(4)).await;
    assert!(!leaked_unknown.load(Ordering::SeqCst));

    let _ = stop.send(());
    let _ = scheduler.await;
    tracker_task.abort();
    peer_task.abort();
    restarted.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_torrents_and_unknown_magnets_never_contact_fallback_trackers() {
    let folder = tempfile::tempdir().unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let private_tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fallback_url = format!("http://{}/announce", fallback.local_addr().unwrap());
    let private_url = format!("http://{}/announce?passkey=secret", private_tracker.local_addr().unwrap());
    let discovery = Discovery {
        fallback_trackers: vec![fallback_url],
        metadata_timeout: Duration::from_secs(1),
    };
    let transfers = setup_with_discovery(&folder, discovery, 2).await;

    let magnet_hash = "c".repeat(40);
    let trackerless_hash = "d".repeat(40);
    let magnet_uri = format!("magnet:?xt=urn:btih:{magnet_hash}&tr={private_url}");
    let trackerless_uri = format!("magnet:?xt=urn:btih:{trackerless_hash}");
    let private_torrent = [
        b"d8:announce".as_slice(),
        format!("{}:{private_url}", private_url.len()).as_bytes(),
        b"4:info",
        PRIVATE_INFO,
        b"e",
    ]
    .concat();

    transfers.add_magnet(&magnet_uri, None, Kind::Download, false).await.unwrap();
    transfers.add_magnet(&trackerless_uri, None, Kind::Download, false).await.unwrap();
    transfers.add_torrent_bytes(private_torrent.into(), None, Kind::Download, false).await.unwrap();

    let _ = timeout(Duration::from_secs(3), announce(&private_tracker)).await.unwrap();
    wait_for_state(&transfers, &trackerless_hash, State::Error, Duration::from_secs(3)).await;
    wait_for_state(&transfers, &magnet_hash, State::Error, Duration::from_secs(3)).await;
    assert!(timeout(Duration::from_millis(300), announce(&fallback)).await.is_err());

    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_and_removal_cancel_metadata_resolution_without_timeout_errors() {
    let folder = tempfile::tempdir().unwrap();
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent_url = format!("http://{}/announce", silent.local_addr().unwrap());
    let discovery = Discovery {
        fallback_trackers: vec![silent_url],
        metadata_timeout: Duration::from_millis(400),
    };
    let transfers = setup_with_discovery(&folder, discovery, 2).await;
    let paused_hash = "e".repeat(40);
    let removed_hash = "f".repeat(40);

    transfers
        .add(&paused_hash, Pick::files_or("tt1111111", None, Choice::All), Kind::Download, false)
        .await
        .unwrap();
    transfers
        .add(&removed_hash, Pick::files_or("tt2222222", None, Choice::All), Kind::Download, false)
        .await
        .unwrap();

    transfers
        .change(
            &paused_hash,
            Change {
                paused: Some(true),
                kind: None,
                notify_when_ready: None,
                queue_position: None,
            },
        )
        .await
        .unwrap();
    transfers.remove(&removed_hash, false).await.unwrap();

    tokio::time::sleep(Duration::from_millis(600)).await;
    let paused = transfers.transfer(&paused_hash).unwrap();
    assert_eq!(paused.state, State::Paused);
    assert!(paused.error.is_none());
    assert!(transfers.transfer(&removed_hash).is_none());
    assert!(!transfers.search.is_failed(&paused_hash));
    assert!(!transfers.search.is_failed(&removed_hash));

    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resolved_public_catalog_download_respects_concurrency_queue_limit() {
    let folder = tempfile::tempdir().unwrap();
    let fallback = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fallback_url = format!("http://{}/announce", fallback.local_addr().unwrap());
    let reply = peer_reply(&seed, 1800);
    let peer_task = spawn_synthetic_peer(seed, PUBLIC_INFO);
    let tracker_task = tokio::spawn(async move {
        loop {
            let stream = announce(&fallback).await;
            write_http_ok(stream, &reply).await;
        }
    });
    let discovery = Discovery {
        fallback_trackers: vec![fallback_url],
        metadata_timeout: Duration::from_secs(5),
    };
    let transfers = setup_with_discovery(&folder, discovery, 1).await;
    let first = transfers
        .add_torrent_bytes(super::FILE, None, Kind::Download, false)
        .await
        .unwrap();
    transfers.wait_for_metadata(&first.id, Duration::from_secs(2)).await.unwrap();
    transfers.refresh_engine().await;
    transfers.reconcile(Default::default(), crate::transfers::now()).await;

    let second_hash = info_hash_of(&transfers.session, PUBLIC_INFO).await;
    transfers
        .add(&second_hash, Pick::files_or("tt1234567", None, Choice::All), Kind::Download, false)
        .await
        .unwrap();
    transfers.wait_for_metadata(&second_hash, Duration::from_secs(4)).await.unwrap();
    transfers.refresh_engine().await;
    transfers.reconcile(Default::default(), crate::transfers::now()).await;
    assert_eq!(transfers.transfer(&second_hash).unwrap().state, State::Queued);

    transfers.remove(&first.id, false).await.unwrap();
    transfers.refresh_engine().await;
    transfers.reconcile(Default::default(), crate::transfers::now()).await;
    let time_to_first_bytes = wait_for_first_bytes(&transfers, &second_hash, Duration::from_secs(5)).await;
    assert!(time_to_first_bytes < Duration::from_secs(5));

    tracker_task.abort();
    peer_task.abort();
    transfers.session.stop().await;
}
