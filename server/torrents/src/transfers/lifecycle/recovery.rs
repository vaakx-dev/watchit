use std::time::Duration;

use axum::{Router, routing::get};
use librqbit::{CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::timeout;

use super::{Kind, setup};

const WAIT: Duration = Duration::from_secs(7);

async fn accept_peer(listener: &TcpListener, bitfield: u8) -> TcpStream {
    let mut handshake = [0; 68];
    let mut socket = loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        if socket.read_exact(&mut handshake).await.is_ok() && handshake.starts_with(b"\x13BitTorrent protocol") {
            break socket;
        }
    };
    handshake[20..28].fill(0);
    handshake[48..].fill(b'S');
    socket.write_all(&handshake).await.unwrap();
    socket.write_all(&[0, 0, 0, 2, 5, bitfield, 0, 0, 0, 1, 1]).await.unwrap();
    socket
}

async fn next_request(socket: &mut TcpStream) -> Vec<u8> {
    loop {
        let size = socket.read_u32().await.unwrap();
        let mut message = vec![0; size as usize];
        socket.read_exact(&mut message).await.unwrap();
        if message.first() == Some(&6) {
            return message;
        }
    }
}

async fn slow_download(
    transfers: &std::sync::Arc<super::Transfers>,
    minimum: u32,
) -> (String, TcpListener, watch::Receiver<u32>, tokio::task::AbortHandle) {
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = seed.local_addr().unwrap().port();
    let url = format!("http://{}/announce", tracker.local_addr().unwrap());
    let (announce, requests) = watch::channel(0);
    let app = Router::new().route(
        "/announce",
        get(move || {
            announce.send_modify(|count| *count += 1);
            async move {
                [
                    format!("d8:intervali3600e12:min intervali{minimum}e5:peers6:").as_bytes(),
                    b"\x7f\x00\x00\x01",
                    &port.to_be_bytes(),
                    b"e",
                ]
                .concat()
            }
        }),
    );
    let server = tokio::spawn(axum::serve(tracker, app).into_future());
    let hash = b"\x84\x76\x7b\xd5\x8a\xee\x2f\xe4\xd4\x0e\x8d\x2a\xcd\xc3\x26\x86\x41\xd5\xe1\x76";
    let torrent = [
        format!("d8:announce{}:{url}", url.len()).as_bytes(),
        b"4:infod6:lengthi65536e4:name8:slow.mp412:piece lengthi32768e6:pieces40:",
        hash,
        hash,
        b"7:privatei1eee",
    ]
    .concat();
    let download = transfers.add_torrent_bytes(torrent.into(), None, Kind::Download, false).await.unwrap();
    let handle = transfers.ready_handle(&download.id).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    (download.id, seed, requests, server.abort_handle())
}

async fn send_block(peer: &mut TcpStream, request: &[u8]) {
    let piece = [&[7u8][..], &request[1..9], &[b'x'; 16384]].concat();
    peer.write_u32(piece.len() as u32).await.unwrap();
    peer.write_all(&piece).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_peer_keeps_its_slot_without_reporting_stalls_between_blocks() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let (id, seed, requests, server) = slow_download(&transfers, 2).await;
    let handle = transfers.ready_handle(&id).await.unwrap();
    let waiting = transfers.add_torrent_bytes(super::FILE, None, Kind::Download, false).await.unwrap();
    let mut events = transfers.subscribe();
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = transfers.clone();
    let scheduler = tokio::spawn(async move {
        worker
            .run_scheduler(async {
                let _ = stopping.await;
            })
            .await
    });
    let mut peer = timeout(WAIT, accept_peer(&seed, 0xc0)).await.unwrap();
    for _ in 0..4 {
        let request = timeout(WAIT, next_request(&mut peer)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(3200)).await;
        assert_eq!(transfers.transfer(&waiting.id).unwrap().state, super::State::Queued);
        send_block(&mut peer, &request).await;
    }
    timeout(WAIT, handle.wait_until_completed()).await.unwrap().unwrap();
    stop.send(()).unwrap();
    scheduler.await.unwrap();
    let mut observed = false;
    while let Ok(event) = events.try_recv() {
        if let crate::transfers::TransferEvent::Changed(item) = event
            && item.id == id
            && item.peers == Some(1)
        {
            observed = true;
            assert_eq!(item.stalled_since, None);
            assert_eq!(item.stall_reason, None);
            assert_eq!(item.recovery_attempts, None);
            assert_eq!(item.retry_at, None);
        }
    }
    assert!(observed);
    assert_eq!(handle.stats().progress_bytes, 65536);
    assert_eq!(*requests.borrow(), 1);
    server.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_partial_block_or_reader_cancels_pending_discovery_until_a_new_stall() {
    for open_reader in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let transfers = setup(&folder).await;
        transfers.settings.write().unwrap().while_watching = crate::bandwidth::WhileWatching::None;
        let (id, seed, mut requests, server) = slow_download(&transfers, 2).await;
        let handle = transfers.ready_handle(&id).await.unwrap();
        transfers.refresh_engine().await;
        transfers.reconcile(Default::default(), 0).await;
        let mut peer = timeout(WAIT, accept_peer(&seed, 0xc0)).await.unwrap();
        let request = timeout(WAIT, next_request(&mut peer)).await.unwrap();
        transfers.refresh_engine().await;
        for time in [1, 3, 10] {
            transfers.reconcile(Default::default(), time).await;
        }
        assert_eq!(transfers.transfer(&id).unwrap().recovery_attempts, Some(1));
        let reader = if open_reader {
            let file = transfers.open_file(&id, 0).await.unwrap();
            transfers.reconcile(Default::default(), 11).await;
            Some(file)
        } else {
            send_block(&mut peer, &request).await;
            None
        };
        assert!(timeout(Duration::from_millis(2400), requests.wait_for(|count| *count > 1)).await.is_err());
        let stats = handle.stats();
        assert_eq!(stats.progress_bytes, 0);
        assert_eq!(stats.live.unwrap().snapshot.fetched_bytes, if open_reader { 0 } else { 16384 });
        drop(reader);
        transfers.refresh_engine().await;
        for time in [12, 13, 22] {
            transfers.reconcile(Default::default(), time).await;
        }
        assert_eq!(transfers.transfer(&id).unwrap().recovery_attempts, Some(1), "reader: {open_reader}");
        timeout(WAIT, requests.wait_for(|count| *count == 2)).await.unwrap().unwrap();
        server.abort();
        transfers.session.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exhausted_peer_triggers_discovery_before_the_slot_yields() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let (id, seed, mut requests, server) = slow_download(&transfers, 2).await;
    let handle = transfers.ready_handle(&id).await.unwrap();
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = transfers.clone();
    let scheduler = tokio::spawn(async move {
        worker
            .run_scheduler(async {
                let _ = stopping.await;
            })
            .await
    });
    let mut peer = timeout(WAIT, accept_peer(&seed, 0x80)).await.unwrap();
    for _ in 0..2 {
        let request = timeout(WAIT, next_request(&mut peer)).await.unwrap();
        send_block(&mut peer, &request).await;
    }
    timeout(WAIT, async {
        requests.wait_for(|count| *count == 2).await.unwrap();
        assert_eq!(handle.stats().progress_bytes, 32768);
        assert_eq!(transfers.transfer(&id).unwrap().stalled_since, None);
        peer.write_all(&[0, 0, 0, 5, 4, 0, 0, 0, 1]).await.unwrap();
        for _ in 0..2 {
            let request = next_request(&mut peer).await;
            send_block(&mut peer, &request).await;
        }
        handle.wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    scheduler.await.unwrap();
    assert_eq!(*requests.borrow(), 2);
    server.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_peer_keeps_normal_backoff_until_the_download_needs_help() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let (id, seed, requests, server) = slow_download(&transfers, 3600).await;
    transfers.refresh_engine().await;
    transfers.reconcile(Default::default(), 0).await;
    let mut peer = timeout(WAIT, accept_peer(&seed, 0xc0)).await.unwrap();
    timeout(WAIT, next_request(&mut peer)).await.unwrap();
    drop(peer);
    assert!(timeout(Duration::from_millis(4200), accept_peer(&seed, 0xc0)).await.is_err());
    transfers.refresh_engine().await;
    for time in [1, 3] {
        transfers.reconcile(Default::default(), time).await;
    }
    let mut peer = timeout(Duration::from_secs(2), accept_peer(&seed, 0xc0)).await.unwrap();
    for _ in 0..4 {
        let request = timeout(WAIT, next_request(&mut peer)).await.unwrap();
        send_block(&mut peer, &request).await;
    }
    let handle = transfers.ready_handle(&id).await.unwrap();
    timeout(WAIT, handle.wait_until_completed()).await.unwrap().unwrap();
    assert_eq!(*requests.borrow(), 1);
    server.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lone_partial_download_finds_a_late_seed_without_losing_verified_pieces() {
    let seed = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce", tracker.local_addr().unwrap());
    let partial = [b'x'; 16384];
    let complete = [partial, [b'y'; 16384]].concat();
    let source = seed.path().join("clip.mp4");
    std::fs::write(&source, &complete).unwrap();
    let session = Session::new_with_opts(
        seed.path().to_owned(),
        SessionOptions {
            dht: None,
            disable_local_service_discovery: true,
            disable_trackers: true,
            listen: Some(ListenerOptions {
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                ipv4_only: true,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let options = CreateTorrentOptions {
        trackers: vec![url],
        piece_length: Some(16384),
        ..Default::default()
    };
    let (torrent, seeder) = session.create_and_serve_torrent(&source, options).await.unwrap();
    timeout(WAIT, seeder.wait_until_completed()).await.unwrap().unwrap();
    let hash = torrent.info_hash().as_string().to_ascii_lowercase();
    let output = transfers.settings().torrents_folder().join(&hash);
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("clip.mp4"), partial).unwrap();
    let port = session.listen_addr().unwrap().port();
    let slow = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow_port = slow.local_addr().unwrap().port();
    let (announce, requests) = watch::channel(0);
    let app = Router::new().route(
        "/announce",
        get(move || {
            announce.send_modify(|count| *count += 1);
            let first = *announce.borrow() == 1;
            async move {
                let (interval, address) = if first { (1, slow_port) } else { (3600, port) };
                [
                    format!("d8:intervali{interval}e5:peers6:").as_bytes(),
                    b"\x7f\x00\x00\x01",
                    &address.to_be_bytes(),
                    b"e",
                ]
                .concat()
            }
        }),
    );
    let server = tokio::spawn(axum::serve(tracker, app).into_future());
    transfers
        .add_torrent_bytes(torrent.as_bytes().unwrap(), None, Kind::Download, false)
        .await
        .unwrap();
    let handle = transfers.ready_handle(&hash).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    transfers.reconcile(Default::default(), 0).await;
    let mut held = timeout(WAIT, accept_peer(&slow, 0xc0)).await.unwrap();
    timeout(WAIT, next_request(&mut held)).await.unwrap();
    assert_eq!(handle.stats().progress_bytes, 16384);
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = transfers.clone();
    let scheduler = tokio::spawn(async move {
        worker
            .run_scheduler(async {
                let _ = stopping.await;
            })
            .await
    });
    timeout(WAIT, handle.wait_until_completed())
        .await
        .expect("second seed never received the stalled request")
        .unwrap();
    assert_eq!(*requests.borrow(), 2);
    stop.send(()).unwrap();
    scheduler.await.unwrap();
    assert_eq!(std::fs::read(output.join("clip.mp4")).unwrap(), complete);
    transfers.refresh_engine().await;
    let finished = transfers.transfer(&hash).unwrap();
    assert_eq!(finished.downloaded_bytes, 32768);
    assert_eq!(finished.retry_at, None);
    assert_eq!(finished.recovery_attempts, None);
    server.abort();
    session.stop().await;
    transfers.session.stop().await;
}
