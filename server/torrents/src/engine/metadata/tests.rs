use std::time::Duration;

use librqbit::SessionOptions;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::*;

const INFO: &[u8] = b"d6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x727:privatei1ee";

async fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

fn url(tracker: &TcpListener) -> String {
    format!("http://{}/announce", tracker.local_addr().unwrap())
}

async fn session(path: &Path, fallback: Option<&TcpListener>) -> Arc<Session> {
    let options = SessionOptions {
        dht: None,
        disable_local_service_discovery: true,
        trackers: fallback.into_iter().map(|tracker| url(tracker).parse().unwrap()).collect(),
        ..Default::default()
    };
    Session::new_with_opts(path.to_owned(), options).await.unwrap()
}

async fn announce(tracker: &TcpListener) -> TcpStream {
    loop {
        let (mut stream, _) = tracker.accept().await.unwrap();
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

async fn respond(tracker: &TcpListener, status: &str, body: &[u8]) {
    let mut stream = announce(tracker).await;
    let headers = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(headers.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
}

async fn handshake(seed: &TcpListener) -> (TcpStream, [u8; 68]) {
    loop {
        let (mut stream, _) = seed.accept().await.unwrap();
        let mut handshake = [0; 68];
        if stream.read_exact(&mut handshake).await.is_ok() && handshake.starts_with(b"\x13BitTorrent protocol") {
            return (stream, handshake);
        }
    }
}

async fn send_metadata(seed: &TcpListener) {
    let (mut stream, mut handshake) = handshake(seed).await;
    handshake[48..].fill(b'S');
    stream.write_all(&handshake).await.unwrap();
    let hello = format!("\x14\x00d1:md11:ut_metadatai3ee13:metadata_sizei{}ee", INFO.len());
    stream.write_u32(hello.len() as u32).await.unwrap();
    stream.write_all(hello.as_bytes()).await.unwrap();
    loop {
        let length = stream.read_u32().await.unwrap();
        let mut message = vec![0; length as usize];
        stream.read_exact(&mut message).await.unwrap();
        if message.starts_with(b"\x14\x03") {
            break;
        }
    }
    let header = format!("\x14\x03d8:msg_typei1e5:piecei0e10:total_sizei{}ee", INFO.len());
    stream.write_u32((header.len() + INFO.len()) as u32).await.unwrap();
    stream.write_all(header.as_bytes()).await.unwrap();
    stream.write_all(INFO).await.unwrap();
    stream.read_to_end(&mut Vec::new()).await.unwrap();
}

async fn attach(session: &Arc<Session>, folder: &Path, metadata: &Metadata, tracker_handoff: Option<TrackerHandoff>) -> Handle {
    let request = AddRequest {
        output_folder: folder.to_owned(),
        only_files: vec![0],
        paused: true,
        trackers: Trackers::Private,
        tracker_handoff,
    };
    let handle = add_resolved(session, metadata, request, &[]).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    session.unpause(&handle).await.unwrap();
    handle
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_files_never_announce_to_the_session_fallback() {
    for has_tracker in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let fallback = listener().await;
        let tracker = listener().await;
        let session = session(folder.path(), Some(&fallback)).await;
        let mut bytes = vec![b'd'];
        if has_tracker {
            let url = url(&tracker);
            bytes.extend_from_slice(format!("8:announce{}:{url}", url.len()).as_bytes());
        }
        bytes.extend_from_slice(b"4:info");
        bytes.extend_from_slice(INFO);
        bytes.push(b'e');
        let (_, metadata) = parse_torrent_bytes(&session, bytes.into()).await.unwrap();
        let handle = attach(&session, folder.path(), &metadata, None).await;
        if has_tracker {
            timeout(Duration::from_secs(3), respond(&tracker, "200 OK", b"d8:intervali120e5:peers0:e"))
                .await
                .unwrap();
        }
        assert!(timeout(Duration::from_millis(300), announce(&fallback)).await.is_err());
        session.pause(&handle).await.unwrap();
        session.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_metadata_peers_rotate_without_crowding_out_a_new_source() {
    let folder = tempfile::tempdir().unwrap();
    let session = session(folder.path(), None).await;
    let torrent = [b"d4:info".as_slice(), INFO, b"e"].concat();
    let (hash, _) = parse_torrent_bytes(&session, torrent.into()).await.unwrap();
    let tracker = listener().await;
    let seed = listener().await;
    let sources = Trackers::Magnet(vec![url(&tracker)]);
    let (events, mut attempts) = tokio::sync::mpsc::channel(32);
    let mut peers = tokio::task::JoinSet::new();
    let mut addresses = Vec::new();
    for index in 0..8 {
        let peer = listener().await;
        addresses.extend_from_slice(&[127, 0, 0, 1]);
        addresses.extend_from_slice(&peer.local_addr().unwrap().port().to_be_bytes());
        let events = events.clone();
        peers.spawn(async move {
            loop {
                let (stream, _) = handshake(&peer).await;
                if events.send((index, stream)).await.is_err() {
                    break;
                }
            }
        });
    }
    let serve = async {
        let body = [b"d8:intervali1800e12:min intervali11e5:peers48:".as_slice(), &addresses, b"e"].concat();
        respond(&tracker, "200 OK", &body).await;
        for pass in 0..2 {
            let mut round = std::collections::HashSet::new();
            let (index, stream) = attempts.recv().await.unwrap();
            let started = tokio::time::Instant::now();
            round.insert(index);
            drop(stream);
            for _ in 1..8 {
                let (index, stream) = attempts.recv().await.unwrap();
                assert!(round.insert(index));
                drop(stream);
            }
            if pass == 1 {
                assert!(started.elapsed() >= Duration::from_secs(3));
            }
        }
        let mut stalled = Vec::new();
        for _ in 0..4 {
            stalled.push(attempts.recv().await.unwrap());
        }
        assert!(timeout(Duration::from_millis(750), attempts.recv()).await.is_err());
        let body = [
            b"d8:intervali1800e12:min intervali120e5:peers6:\x7f\x00\x00\x01".as_slice(),
            &seed.local_addr().unwrap().port().to_be_bytes(),
            b"e",
        ]
        .concat();
        respond(&tracker, "200 OK", &body).await;
        send_metadata(&seed).await;
    };
    let (metadata, ()) = timeout(Duration::from_secs(18), async {
        tokio::join!(resolve(&session, &hash, &sources, &[], Default::default()), serve)
    })
    .await
    .unwrap();
    assert!(metadata.unwrap().private);
    session.stop().await;
}

enum Resolution {
    ReturningPeer,
    EmptyAnnounce,
    RejectedPrimary,
}

async fn handoff(resolution: Resolution) {
    let rejected = matches!(resolution, Resolution::RejectedPrimary);
    let folder = tempfile::tempdir().unwrap();
    let session = session(folder.path(), None).await;
    let torrent = [b"d4:info".as_slice(), INFO, b"e"].concat();
    let (hash, _) = parse_torrent_bytes(&session, torrent.into()).await.unwrap();
    let primary = listener().await;
    let source = listener().await;
    let seed = listener().await;
    let mut trackers = vec![url(&source)];
    if rejected {
        trackers.insert(0, url(&primary));
    }
    let sources = Trackers::Magnet(trackers);
    let serve = async {
        if rejected {
            respond(&primary, "429 Too Many Requests\r\nRetry-After: 120", b"").await;
        }
        let started = tokio::time::Instant::now();
        if matches!(resolution, Resolution::EmptyAnnounce) {
            respond(&source, "200 OK", b"d8:intervali1800e12:min intervali2e5:peers0:e").await;
        }
        let body = [
            b"d8:intervali1800e12:min intervali120e5:peers6:\x7f\x00\x00\x01".as_slice(),
            &seed.local_addr().unwrap().port().to_be_bytes(),
            b"e",
        ]
        .concat();
        respond(&source, "200 OK", &body).await;
        if matches!(resolution, Resolution::EmptyAnnounce) {
            assert!(started.elapsed() >= Duration::from_secs(2));
        }
        if matches!(resolution, Resolution::ReturningPeer) {
            drop(handshake(&seed).await);
            drop(handshake(&seed).await);
        }
        send_metadata(&seed).await;
    };
    let handoff = TrackerHandoff::default();
    let (metadata, ()) = tokio::join!(resolve(&session, &hash, &sources, &[], handoff.clone()), serve);
    let metadata = metadata.unwrap();
    assert!(metadata.private);
    let handle = attach(&session, folder.path(), &metadata, Some(handoff)).await;
    if !rejected {
        let (_peer, resumed) = handshake(&seed).await;
        assert_eq!(&resumed[28..48], &handle.info_hash().0);
    }
    session.pause(&handle).await.unwrap();
    session.unpause(&handle).await.unwrap();
    handle.request_peer_discovery();
    let stats = handle.stats().live.unwrap().tracker_stats;
    assert_eq!(stats.failed, usize::from(rejected));
    assert_eq!(stats.with_peers, usize::from(!rejected));
    tokio::select! {
        _ = announce(&source) => panic!("repeated metadata announce"),
        _ = announce(&primary) => panic!("ignored Retry-After"),
        _ = handshake(&seed), if rejected => panic!("replayed peer from a different private tracker"),
        _ = tokio::time::sleep(Duration::from_millis(300)) => {},
    }
    session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_metadata_peer_survives_handoff_without_reannouncing() {
    timeout(Duration::from_secs(15), handoff(Resolution::ReturningPeer)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unresolved_magnet_refreshes_an_empty_tracker_after_its_minimum() {
    timeout(Duration::from_secs(6), handoff(Resolution::EmptyAnnounce)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_handoff_keeps_the_first_trackers_refusal_and_excludes_other_peers() {
    timeout(Duration::from_secs(5), handoff(Resolution::RejectedPrimary)).await.unwrap();
}
