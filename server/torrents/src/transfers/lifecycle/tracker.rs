use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::time::timeout;

use super::{Bytes, Kind, Transfers, setup};
use crate::transfers::model::TrackerStats;

const WAIT: Duration = Duration::from_secs(5);
const SECRET: &str = "testsecret";
const PRIVATE_INFO: &[u8] = b"4:infod6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x727:privatei1eee";

async fn start(transfers: &std::sync::Arc<Transfers>, tracker: &str) -> String {
    let url = format!("{tracker}/announce?key={SECRET}");
    let mut metadata = format!("d8:announce{}:{url}", url.len()).into_bytes();
    metadata.extend_from_slice(PRIVATE_INFO);
    let upload = transfers
        .add_torrent_bytes(Bytes::from(metadata), None, Kind::Download, false)
        .await
        .unwrap();
    let handle = transfers.ready_handle(&upload.id).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    assert!(transfers.transfer(&upload.id).unwrap().tracker_stats.is_none());
    transfers.reconcile(Default::default(), 0).await;
    let stats = transfers.transfer(&upload.id).unwrap().tracker_stats.unwrap();
    assert_eq!(stats.pending, 1);
    upload.id
}

async fn observed(transfers: &Transfers, id: &str) -> TrackerStats {
    timeout(WAIT, async {
        loop {
            transfers.refresh_engine().await;
            let snapshot = transfers.transfer(id).unwrap();
            let json = serde_json::to_string(&snapshot).unwrap();
            assert!(!json.contains(SECRET) && !json.contains("127.0.0.1"));
            let stats = snapshot.tracker_stats.unwrap();
            if stats.pending == 0 {
                return stats;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

async fn announce(tracker: &TcpListener) -> tokio::net::TcpStream {
    loop {
        let (mut connection, _) = tracker.accept().await.unwrap();
        let mut request = Vec::new();
        while let Ok(byte) = connection.read_u8().await {
            request.push(byte);
            if request.ends_with(b"\r\n\r\n") || request.len() > 8192 {
                break;
            }
        }
        if request.starts_with(b"GET /announce?") && String::from_utf8_lossy(&request).contains(SECRET) {
            return connection;
        }
    }
}

async fn http_reply(tracker: &TcpListener, body: &[u8]) {
    let connection = timeout(WAIT, announce(tracker)).await.unwrap();
    send_http(connection, body).await;
}

async fn send_http(mut connection: tokio::net::TcpStream, body: &[u8]) {
    let headers = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    connection.write_all(headers.as_bytes()).await.unwrap();
    connection.write_all(body).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_http_distinguishes_an_empty_announce_from_a_rejection() {
    for (body, counts) in [
        (b"d8:intervali3600e5:peers0:e".as_slice(), (1, 0, 0)),
        (b"d14:failure reason10:testsecrete", (0, 1, 0)),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let transfers = setup(&folder).await;
        let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
        http_reply(&tracker, body).await;
        let stats = observed(&transfers, &hash).await;
        assert_eq!((stats.empty, stats.failed, stats.with_peers), counts);
        transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
        assert!(timeout(Duration::from_millis(150), announce(&tracker)).await.is_err());
        transfers.session.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_udp_reports_the_announce_not_the_connection_handshake() {
    let peer = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = [b"\x7f\x00\x00\x01".as_slice(), &peer.local_addr().unwrap().port().to_be_bytes()].concat();
    for (action, peers, counts) in [(1u32, &[][..], (1, 0, 0)), (3, SECRET.as_bytes(), (0, 1, 0)), (1, &address, (0, 0, 1))] {
        let folder = tempfile::tempdir().unwrap();
        let transfers = setup(&folder).await;
        let tracker = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let hash = start(&transfers, &format!("udp://{}", tracker.local_addr().unwrap())).await;
        let mut buf = [0; 1500];
        let (_, from) = timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
        assert_eq!(&buf[8..12], &0u32.to_be_bytes());
        let connection = [&0u32.to_be_bytes()[..], &buf[12..16], &17u64.to_be_bytes()].concat();
        tracker.send_to(&connection, from).await.unwrap();
        let (_, from) = timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
        assert_eq!(&buf[8..12], &1u32.to_be_bytes());
        transfers.refresh_engine().await;
        assert_eq!(transfers.transfer(&hash).unwrap().tracker_stats.unwrap().pending, 1);
        let mut response = [&action.to_be_bytes()[..], &buf[12..16]].concat();
        if action == 1 {
            response.extend_from_slice(&3600u32.to_be_bytes());
            response.extend_from_slice(&0u64.to_be_bytes());
        }
        response.extend_from_slice(peers);
        tracker.send_to(&response, from).await.unwrap();
        let stats = observed(&transfers, &hash).await;
        assert_eq!((stats.empty, stats.failed, stats.with_peers), counts);
        transfers.session.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn udp_retries_a_lost_announce_independently_of_the_success_interval() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("udp://{}", tracker.local_addr().unwrap())).await;
    let mut buf = [0; 1500];
    let (_, from) = timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    let connection = [&0u32.to_be_bytes()[..], &buf[12..16], &17u64.to_be_bytes()].concat();
    tracker.send_to(&connection, from).await.unwrap();
    timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    assert_eq!(&buf[8..12], &1u32.to_be_bytes());
    let mut reply = [&1u32.to_be_bytes()[..], &buf[12..16], &30u32.to_be_bytes(), &0u64.to_be_bytes()].concat();
    let started = tokio::time::Instant::now();
    tracker.send_to(&reply, from).await.unwrap();
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
    timeout(Duration::from_secs(32), tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    assert!(started.elapsed() >= Duration::from_secs(30));
    assert_eq!(&buf[8..12], &1u32.to_be_bytes());
    let missed = tokio::time::Instant::now();
    timeout(Duration::from_secs(18), tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    assert!(missed.elapsed() >= Duration::from_millis(14900));
    assert_eq!(&buf[8..12], &1u32.to_be_bytes());
    reply[4..8].copy_from_slice(&buf[12..16]);
    tracker.send_to(&reply, from).await.unwrap();
    timeout(WAIT, async {
        while observed(&transfers, &hash).await.empty == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    transfers.session.stop().await;
}

async fn udp_announce(tracker: &UdpSocket) -> (std::net::SocketAddr, [u8; 4]) {
    let mut buf = [0; 1500];
    let (_, from) = timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    assert_eq!(&buf[8..12], &0u32.to_be_bytes());
    let connection = [&0u32.to_be_bytes()[..], &buf[12..16], &17u64.to_be_bytes()].concat();
    tracker.send_to(&connection, from).await.unwrap();
    let (_, from) = timeout(WAIT, tracker.recv_from(&mut buf)).await.unwrap().unwrap();
    assert_eq!(&buf[8..12], &1u32.to_be_bytes());
    (from, buf[12..16].try_into().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn udp_resume_keeps_a_returned_peer_while_the_other_family_is_silent() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let v4 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = v4.local_addr().unwrap().port();
    let v6 = UdpSocket::bind((std::net::Ipv6Addr::LOCALHOST, port)).await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("udp://localhost:{port}")).await;
    let handle = transfers.ready_handle(&hash).await.unwrap();
    let ((from, tid), _) = tokio::join!(udp_announce(&v4), udp_announce(&v6));
    let reply = [
        &1u32.to_be_bytes()[..],
        &tid,
        &1800u32.to_be_bytes(),
        &0u64.to_be_bytes(),
        &[127, 0, 0, 1],
        &seed.local_addr().unwrap().port().to_be_bytes(),
    ]
    .concat();
    v4.send_to(&reply, from).await.unwrap();
    let (first, original) = timeout(WAIT, handshake(&seed)).await.unwrap();
    transfers.session.pause(&handle).await.unwrap();
    drop(first);
    transfers.session.unpause(&handle).await.unwrap();
    let mut buf = [0; 1500];
    assert!(timeout(Duration::from_millis(500), v4.recv_from(&mut buf)).await.is_err());
    assert!(timeout(Duration::from_millis(100), v6.recv_from(&mut buf)).await.is_err());
    assert_eq!(observed(&transfers, &hash).await.with_peers, 1);
    let (mut peer, resumed) = timeout(WAIT, handshake(&seed)).await.unwrap();
    assert_eq!(original, resumed);
    timeout(WAIT, async {
        send_piece(&mut peer, resumed).await;
        handle.wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn udp_short_empty_second_family_cannot_replace_a_long_success() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let v4 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = v4.local_addr().unwrap().port();
    let v6 = UdpSocket::bind((std::net::Ipv6Addr::LOCALHOST, port)).await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("udp://localhost:{port}")).await;
    let ((from, tid), (other, tid6)) = tokio::join!(udp_announce(&v4), udp_announce(&v6));
    let reply = [
        &1u32.to_be_bytes()[..],
        &tid,
        &1800u32.to_be_bytes(),
        &0u64.to_be_bytes(),
        &[127, 0, 0, 1],
        &seed.local_addr().unwrap().port().to_be_bytes(),
    ]
    .concat();
    v4.send_to(&reply, from).await.unwrap();
    let (_peer, _) = timeout(WAIT, handshake(&seed)).await.unwrap();
    assert_eq!(observed(&transfers, &hash).await.with_peers, 1);
    let empty = [&1u32.to_be_bytes()[..], &tid6, &5u32.to_be_bytes(), &0u64.to_be_bytes()].concat();
    v6.send_to(&empty, other).await.unwrap();
    let mut buf = [0; 1500];
    assert!(timeout(Duration::from_secs(6), v4.recv_from(&mut buf)).await.is_err());
    assert_eq!(observed(&transfers, &hash).await.with_peers, 1);
    transfers.session.stop().await;
}

async fn reply_with_peer(tracker: &TcpListener, seed: &TcpListener) {
    http_reply(tracker, &peer_response(seed)).await;
}

fn peer_response(seed: &TcpListener) -> Vec<u8> {
    [
        b"d8:intervali3600e12:min intervali3600e5:peers6:\x7f\x00\x00\x01".as_slice(),
        &seed.local_addr().unwrap().port().to_be_bytes(),
        b"e",
    ]
    .concat()
}

async fn handshake(seed: &TcpListener) -> (tokio::net::TcpStream, [u8; 68]) {
    loop {
        let (mut peer, _) = seed.accept().await.unwrap();
        let mut bytes = [0; 68];
        if peer.read_exact(&mut bytes).await.is_ok() && bytes.starts_with(b"\x13BitTorrent protocol") {
            return (peer, bytes);
        }
    }
}

async fn retry_peer(seed: &TcpListener) -> (tokio::net::TcpStream, [u8; 68]) {
    let (first, original) = handshake(seed).await;
    drop(first);
    let (peer, retried) = handshake(seed).await;
    assert_eq!(original, retried);
    (peer, retried)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn metadata_peer_retries_the_same_hash_without_a_second_announce() {
    use crate::engine::{Trackers, parse_torrent_bytes, resolve};

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let bytes = [b"d".as_slice(), PRIVATE_INFO].concat();
    let (hash, _) = parse_torrent_bytes(&transfers.session, bytes.into()).await.unwrap();
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let peer = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = Trackers::Magnet(vec![format!("http://{}/announce?key={SECRET}", tracker.local_addr().unwrap())]);
    let session = transfers.session.clone();
    let metadata = tokio::spawn(async move { resolve(&session, &hash, &source, &[], Default::default()).await });
    reply_with_peer(&tracker, &peer).await;
    let (_connection, _handshake) = timeout(WAIT, retry_peer(&peer)).await.unwrap();
    assert!(timeout(Duration::from_millis(100), announce(&tracker)).await.is_err());
    metadata.abort();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_readmission_reuses_returned_peers_during_tracker_cooldown() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    reply_with_peer(&tracker, &seed).await;
    assert_eq!(observed(&transfers, &hash).await.with_peers, 1);
    let handle = transfers.ready_handle(&hash).await.unwrap();
    let (first, original) = timeout(WAIT, handshake(&seed)).await.unwrap();
    transfers.session.pause(&handle).await.unwrap();
    drop(first);
    transfers.session.unpause(&handle).await.unwrap();
    assert!(timeout(Duration::from_millis(250), announce(&tracker)).await.is_err());
    let (_peer, resumed) = timeout(WAIT, handshake(&seed)).await.unwrap();
    assert_eq!(original, resumed);
    transfers.session.stop().await;
}

async fn send_piece(peer: &mut tokio::net::TcpStream, mut handshake: [u8; 68]) {
    handshake[20..28].fill(0);
    handshake[48..].fill(b'X');
    peer.write_all(&handshake).await.unwrap();
    peer.write_all(b"\x00\x00\x00\x02\x05\x80\x00\x00\x00\x01\x01").await.unwrap();
    loop {
        let size = peer.read_u32().await.unwrap();
        let mut message = vec![0; size as usize];
        peer.read_exact(&mut message).await.unwrap();
        if message.first() == Some(&6) {
            break;
        }
    }
    peer.write_all(b"\x00\x00\x00\x0a\x07\x00\x00\x00\x00\x00\x00\x00\x00x").await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_download_discovers_a_new_seed_when_the_tracker_permits_refresh() {
    discover_seed(b"d8:intervali1800e12:min intervali2e5:peers0:e").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_regular_interval_does_not_block_demand_for_new_peers() {
    discover_seed(b"d8:intervali1800e5:peers0:e").await;
}

async fn discover_seed(initial: &[u8]) {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let started = tokio::time::Instant::now();
    http_reply(&tracker, initial).await;
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = transfers.clone();
    let scheduler = tokio::spawn(async move {
        worker
            .run_scheduler(async {
                let _ = stopping.await;
            })
            .await
    });
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    timeout(WAIT, async {
        reply_with_peer(&tracker, &seed).await;
        assert!(started.elapsed() >= Duration::from_secs(2));
        let (mut peer, handshake) = handshake(&seed).await;
        send_piece(&mut peer, handshake).await;
        transfers.ready_handle(&hash).await.unwrap().wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    scheduler.await.unwrap();
    let stats = observed(&transfers, &hash).await;
    assert_eq!((stats.with_peers, stats.empty), (1, 0));
    assert_eq!(transfers.transfer(&hash).unwrap().downloaded_bytes, 1);
    assert!(timeout(Duration::from_millis(100), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sustained_demand_finds_a_seed_after_two_empty_replies() {
    third_announce(b"d8:intervali1800e12:min intervali2e5:peers0:e").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sustained_demand_finds_a_seed_without_an_explicit_minimum() {
    third_announce(b"d8:intervali1800e5:peers0:e").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn persistent_http_stall_coalesces_repeated_demand_without_a_long_sleep() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let handle = transfers.ready_handle(&hash).await.unwrap();
    let empty = b"d8:intervali1800e12:min intervali2e5:peers0:e";
    http_reply(&tracker, empty).await;
    handle.request_peer_discovery();
    http_reply(&tracker, empty).await;
    for _ in 0..3 {
        let started = tokio::time::Instant::now();
        for _ in 0..100 {
            handle.request_peer_discovery();
        }
        let next = timeout(Duration::from_secs(16), announce(&tracker)).await.unwrap();
        assert!(started.elapsed() >= Duration::from_secs(8));
        send_http(next, empty).await;
    }
    transfers.session.stop().await;
}

async fn third_announce(empty: &[u8]) {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let handle = transfers.ready_handle(&hash).await.unwrap();
    http_reply(&tracker, empty).await;
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    handle.request_peer_discovery();
    http_reply(&tracker, empty).await;
    let second = tokio::time::Instant::now();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for _ in 0..20 {
        handle.request_peer_discovery();
    }
    let third = timeout(Duration::from_secs(14), announce(&tracker)).await.unwrap();
    assert!(second.elapsed() >= Duration::from_secs(8));
    send_http(third, &peer_response(&seed)).await;
    timeout(WAIT, async {
        let (mut peer, bytes) = handshake(&seed).await;
        send_piece(&mut peer, bytes).await;
        handle.wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_demand_does_not_announce_when_the_minimum_expires() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let handle = transfers.ready_handle(&hash).await.unwrap();
    http_reply(&tracker, b"d8:intervali1800e12:min intervali2e5:peers0:e").await;
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    handle.request_peer_discovery();
    assert!(timeout(Duration::from_secs(1), announce(&tracker)).await.is_err());
    handle.cancel_peer_discovery();
    assert!(timeout(Duration::from_secs(2), announce(&tracker)).await.is_err());
    handle.request_peer_discovery();
    http_reply(&tracker, b"d8:intervali1800e5:peers0:e").await;
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_http_tracker_can_answer_without_being_cut_off() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let connection = timeout(WAIT, announce(&tracker)).await.unwrap();
    tokio::time::sleep(Duration::from_secs(4)).await;
    send_http(connection, b"d8:intervali1800e5:peers0:e").await;
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_http_timeouts_under_demand_allow_a_slow_third_reply() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let _first = timeout(WAIT, announce(&tracker)).await.unwrap();
    transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
    let _second = timeout(WAIT, announce(&tracker)).await.unwrap();
    let started = tokio::time::Instant::now();
    let third = timeout(Duration::from_secs(15), announce(&tracker)).await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(8));
    tokio::time::sleep(Duration::from_secs(4)).await;
    send_http(third, b"d8:intervali1800e5:peers0:e").await;
    timeout(WAIT, async {
        while observed(&transfers, &hash).await.empty == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_discovery_survives_pause_without_bypassing_the_minimum() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let handle = transfers.ready_handle(&hash).await.unwrap();
    let started = tokio::time::Instant::now();
    http_reply(&tracker, b"d8:intervali1800e12:min intervali2e5:peers0:e").await;
    assert_eq!(observed(&transfers, &hash).await.empty, 1);
    handle.request_peer_discovery();
    transfers.session.pause(&handle).await.unwrap();
    transfers.session.unpause(&handle).await.unwrap();
    handle.request_peer_discovery();
    http_reply(&tracker, b"d8:intervali1800e12:min intervali1e5:peers0:e").await;
    assert!(started.elapsed() >= Duration::from_secs(2));
    assert!(started.elapsed() < WAIT);
    for _ in 0..5 {
        handle.request_peer_discovery();
    }
    assert!(timeout(Duration::from_millis(1250), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_http_rate_limit_wins_over_scheduler_refresh_and_backoff() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let mut connection = timeout(WAIT, announce(&tracker)).await.unwrap();
    let started = tokio::time::Instant::now();
    connection
        .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 30\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    drop(connection);
    assert_eq!(observed(&transfers, &hash).await.failed, 1);
    let handle = transfers.ready_handle(&hash).await.unwrap();
    handle.request_peer_discovery();
    assert!(timeout(Duration::from_secs(29), announce(&tracker)).await.is_err());
    http_reply(&tracker, b"d8:intervali1800e5:peers0:e").await;
    assert!(started.elapsed() >= Duration::from_secs(30));
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_http_tracker_retries_once_before_backing_off() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    let _silent = timeout(WAIT, announce(&tracker)).await.unwrap();
    transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
    timeout(WAIT, async {
        assert_eq!(observed(&transfers, &hash).await.failed, 1);
        http_reply(&tracker, b"d8:intervali1800e5:peers0:e").await;
        loop {
            if observed(&transfers, &hash).await.empty == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_peer_gets_a_second_early_retry() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    reply_with_peer(&tracker, &seed).await;
    transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
    let started = tokio::time::Instant::now();
    timeout(Duration::from_secs(11), async {
        let (second, original) = retry_peer(&seed).await;
        drop(second);
        let (mut peer, retried) = handshake(&seed).await;
        assert!(started.elapsed() >= WAIT);
        assert_eq!(original, retried);
        send_piece(&mut peer, retried).await;
        transfers.ready_handle(&hash).await.unwrap().wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    assert!(timeout(Duration::from_millis(100), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_peer_reconnects_and_delivers_a_piece_without_reannouncing() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let seed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = start(&transfers, &format!("http://{}", tracker.local_addr().unwrap())).await;
    reply_with_peer(&tracker, &seed).await;
    assert_eq!(observed(&transfers, &hash).await.with_peers, 1);
    transfers.ready_handle(&hash).await.unwrap().request_peer_discovery();
    timeout(WAIT, async {
        let (mut peer, handshake) = retry_peer(&seed).await;
        send_piece(&mut peer, handshake).await;
        transfers.ready_handle(&hash).await.unwrap().wait_until_completed().await.unwrap();
    })
    .await
    .unwrap();
    transfers.refresh_engine().await;
    assert_eq!(transfers.transfer(&hash).unwrap().downloaded_bytes, 1);
    assert!(timeout(Duration::from_millis(100), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}
