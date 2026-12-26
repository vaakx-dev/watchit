use std::net::SocketAddr;

use axum::Extension;
use futures_util::{SinkExt, StreamExt};
use iroh::{EndpointAddr, RelayUrl, SecretKey};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use watchit_core::{Context, Viewer};
use watchit_party::code::{Invite, generate_short_code, is_invite_code, normalize_short_code};
use watchit_party::hub::{CreateConfig, Hub};
use watchit_party::room::{BUFFER_STALL_TIMEOUT_MS, CreateRoom, MediaUpdate, Room};
use watchit_party::{ClientMessage, IntentAction, Party, RoomMode, ServerMessage};

fn make_room() -> Room {
    Room::new(CreateRoom {
        room_id: "room-1".to_owned(),
        mode: RoomMode::Local,
        invite_code: "K9M-4XQ".to_owned(),
        short_code: "K9M-4XQ".to_owned(),
        host_id: "host".to_owned(),
        host_name: "Alice".to_owned(),
        title_id: Some("movie:1".to_owned()),
        info_hash: Some("deadbeef".to_owned()),
        duration: Some(120.0),
        anyone_can_control: false,
        now_ms: 1_000,
    })
}

#[test]
fn short_code_generation_and_normalization() {
    for _ in 0..32 {
        let code = generate_short_code();
        assert_eq!(code.len(), 7);
        assert_eq!(code.as_bytes()[3], b'-');
        assert_eq!(normalize_short_code(&code), Some(code));
    }
    assert_eq!(normalize_short_code("k9m4xq"), Some("K9M-4XQ".to_owned()));
    assert_eq!(normalize_short_code(" iLo-012 "), Some("110-012".to_owned()));
    assert_eq!(normalize_short_code("ABC-DEFG"), None);
    assert_eq!(normalize_short_code("ABC-DE!"), None);
    assert_eq!(normalize_short_code("ABC-DEU"), None);
}

#[test]
fn invite_code_roundtrip() {
    let key = SecretKey::from_bytes(&[7u8; 32]);
    let relay: RelayUrl = "https://use1-1.relay.n0.iroh-canary.iroh.link."
        .parse()
        .unwrap();
    let addr = EndpointAddr::new(key.public()).with_relay_url(relay.clone());
    let invite = Invite::from_addr("K9M-4XQ".to_owned(), "secret123".to_owned(), &addr);
    let encoded = invite.encode();

    assert!(is_invite_code(&encoded));
    let decoded = Invite::decode(&encoded).unwrap();
    assert_eq!(decoded, invite);
    assert_eq!(decoded.relay_url, Some(relay));

    let without_relay = Invite {
        relay_url: None,
        ..invite
    };
    assert_eq!(Invite::decode(&without_relay.encode()), Some(without_relay));
    assert_eq!(Invite::decode("K9M-4XQ"), None);
    assert_eq!(Invite::decode("WP1-not-valid-json"), None);
}

#[test]
fn sync_state_transitions_and_permissions() {
    let mut room = make_room();
    room.join("guest".to_owned(), "Bob", 1_000);

    assert!(
        room.apply_intent("guest", IntentAction::Play, None, 1_500)
            .is_err()
    );

    let playing = room
        .apply_intent("host", IntentAction::Play, Some(10.0), 2_000)
        .unwrap();
    assert!(playing.playing);
    assert_eq!(playing.anchor_pos, 10.0);
    assert_eq!(playing.anchor_unix_ms, 2_000);
    assert!((room.projected_pos(7_000) - 15.0).abs() < 1e-6);
    assert_eq!(room.projected_pos(500_000), 120.0);

    let paused = room
        .apply_intent("host", IntentAction::Pause, None, 7_000)
        .unwrap();
    assert!(!paused.playing);
    assert!((paused.anchor_pos - 15.0).abs() < 1e-6);

    assert!(room.apply_settings("guest", true).is_err());
    let open = room.apply_settings("host", true).unwrap();
    assert!(open.anyone_can_control);

    let sought = room
        .apply_intent("guest", IntentAction::Seek, Some(42.5), 8_000)
        .unwrap();
    assert_eq!(sought.anchor_pos, 42.5);

    assert!(
        room.apply_media(
            "guest",
            MediaUpdate {
                title_id: "movie:2".to_owned(),
                info_hash: None,
                duration: Some(90.0),
            },
            9_000,
        )
        .is_err()
    );

    let switched = room
        .apply_media(
            "host",
            MediaUpdate {
                title_id: "movie:2".to_owned(),
                info_hash: Some("cafebabe".to_owned()),
                duration: Some(90.0),
            },
            9_000,
        )
        .unwrap();
    assert_eq!(switched.title_id.as_deref(), Some("movie:2"));
    assert_eq!(switched.anchor_pos, 0.0);
    assert!(!switched.playing);

    assert!(room.leave("host", 10_000));
    assert_eq!(room.state().host_id, "guest");
}

#[test]
fn buffering_lockstep_and_stall_timeout() {
    let mut room = make_room();
    room.join("guest-a".to_owned(), "Bob", 1_000);
    room.join("guest-b".to_owned(), "Cara", 1_000);
    room.apply_intent("host", IntentAction::Play, Some(20.0), 2_000)
        .unwrap();

    let stalled = room.apply_buffer("guest-a", true, 24.0, 6_000).unwrap();
    assert!(!stalled.playing);
    assert!((stalled.anchor_pos - 24.0).abs() < 1e-6);
    assert_eq!(stalled.waiting_peers, vec!["guest-a"]);

    let both = room.apply_buffer("guest-b", true, 24.0, 7_000).unwrap();
    assert!(!both.playing);
    assert_eq!(both.waiting_peers, vec!["guest-a", "guest-b"]);

    let still_waiting = room.apply_buffer("guest-a", false, 24.0, 8_000).unwrap();
    assert!(!still_waiting.playing);
    assert_eq!(still_waiting.waiting_peers, vec!["guest-b"]);

    let resumed = room.apply_buffer("guest-b", false, 24.0, 9_000).unwrap();
    assert!(resumed.playing);
    assert!(resumed.waiting_peers.is_empty());
    assert_eq!(resumed.anchor_unix_ms, 9_000);

    room.apply_buffer("guest-a", true, 25.0, 10_000).unwrap();
    assert!(
        room.expire_buffer_stall(10_000 + BUFFER_STALL_TIMEOUT_MS - 1)
            .is_none()
    );
    let timed_out = room
        .expire_buffer_stall(10_000 + BUFFER_STALL_TIMEOUT_MS)
        .unwrap();
    assert!(timed_out.playing);
    assert!(timed_out.waiting_peers.is_empty());

    room.apply_intent("host", IntentAction::Pause, Some(30.0), 30_000)
        .unwrap();
    room.apply_buffer("guest-a", true, 30.0, 31_000).unwrap();
    let stays_paused = room.apply_buffer("guest-a", false, 30.0, 32_000).unwrap();
    assert!(!stays_paused.playing);
}

#[test]
fn local_room_broadcast_and_auto_expiry() {
    let hub = Hub::new();
    let host = hub.create(CreateConfig {
        mode: RoomMode::Local,
        host_name: "Alice".to_owned(),
        title_id: Some("movie:1".to_owned()),
        info_hash: None,
        duration: Some(300.0),
        anyone_can_control: false,
        endpoint_addr: None,
    });
    let compact = host.short_code.replace('-', "").to_lowercase();
    let mut guest = hub.join_local(&compact, "Bob").unwrap();

    assert_eq!(hub.room_count(), 1);
    assert!(hub.join_p2p(&host.short_code, "wrong", "Eve").is_err());

    let reply = hub.handle_message(
        &host.short_code,
        &host.peer_id,
        ClientMessage::Intent {
            action: IntentAction::Play,
            pos: Some(12.0),
        },
    );
    assert!(reply.is_none());

    let broadcast = guest.updates.try_recv().unwrap();
    assert!(broadcast.playing);
    assert_eq!(broadcast.anchor_pos, 12.0);
    assert_eq!(broadcast.peers.len(), 2);

    hub.leave(&host.short_code, &host.peer_id);
    assert_eq!(hub.room_count(), 1);
    hub.leave(&host.short_code, &guest.peer_id);
    assert_eq!(hub.room_count(), 0);
}

#[tokio::test]
async fn websocket_local_room_sync_roundtrip() {
    let dir = std::env::temp_dir().join(format!("watchit-party-test-{}", uuid::Uuid::new_v4()));
    let context = Context::open(dir.clone()).unwrap();
    let party = Party::open(&context);
    let viewer = Viewer {
        profile: 1,
        admin: true,
        region: None,
    };
    let app = watchit_party::router(party).layer(Extension(viewer));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let ws_url = format!("ws://{addr}/api/party/ws");
    let (mut host_ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let (mut guest_ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();

    send_json(
        &mut host_ws,
        &ClientMessage::Create {
            mode: RoomMode::Local,
            name: "Alice".to_owned(),
            title_id: Some("movie:42".to_owned()),
            info_hash: None,
            duration: Some(600.0),
            anyone_can_control: false,
        },
    )
    .await;

    let ServerMessage::Joined { state, .. } = recv_json(&mut host_ws).await else {
        panic!("expected joined message");
    };
    let short_code = state.short_code;

    send_json(
        &mut guest_ws,
        &ClientMessage::Join {
            code: short_code,
            name: "Bob".to_owned(),
        },
    )
    .await;

    let ServerMessage::Joined { state: guest_state, .. } = recv_json(&mut guest_ws).await else {
        panic!("expected guest joined");
    };
    assert_eq!(guest_state.peers.len(), 2);

    let ServerMessage::State { state: host_update } = recv_json(&mut host_ws).await else {
        panic!("expected host state update");
    };
    assert_eq!(host_update.peers.len(), 2);

    send_json(
        &mut host_ws,
        &ClientMessage::Intent {
            action: IntentAction::Play,
            pos: Some(25.0),
        },
    )
    .await;

    let ServerMessage::State { state: synced } = recv_json(&mut guest_ws).await else {
        panic!("expected play sync state");
    };
    assert!(synced.playing);
    assert_eq!(synced.anchor_pos, 25.0);

    send_json(
        &mut guest_ws,
        &ClientMessage::Ping {
            client_unix_ms: 123_456,
        },
    )
    .await;
    let ServerMessage::Pong {
        client_unix_ms,
        server_unix_ms,
    } = recv_json(&mut guest_ws).await
    else {
        panic!("expected pong");
    };
    assert_eq!(client_unix_ms, 123_456);
    assert!(server_unix_ms > 0);

    let _ = host_ws.close(None).await;
    let _ = guest_ws.close(None).await;
    server.abort();
    context.background.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn validates_title_id_and_info_hash_on_create_and_media_update() {
    let room = Room::new(CreateRoom {
        room_id: "room-2".to_owned(),
        mode: RoomMode::Local,
        invite_code: "K9M-4XQ".to_owned(),
        short_code: "K9M-4XQ".to_owned(),
        host_id: "host".to_owned(),
        host_name: "Alice".to_owned(),
        title_id: Some("x".repeat(200)),
        info_hash: Some("not-hex!".to_owned()),
        duration: Some(120.0),
        anyone_can_control: false,
        now_ms: 1_000,
    });
    assert_eq!(room.state().title_id, None);
    assert_eq!(room.state().info_hash, None);

    let mut room = make_room();
    assert!(
        room.apply_media(
            "host",
            MediaUpdate {
                title_id: "x".repeat(129),
                info_hash: None,
                duration: None,
            },
            2_000,
        )
        .is_err()
    );
    assert!(
        room.apply_media(
            "host",
            MediaUpdate {
                title_id: "movie:2".to_owned(),
                info_hash: Some("zzzz".to_owned()),
                duration: None,
            },
            2_000,
        )
        .is_err()
    );
    let updated = room
        .apply_media(
            "host",
            MediaUpdate {
                title_id: "movie:3".to_owned(),
                info_hash: Some("ABCDEF0123456789".to_owned()),
                duration: Some(90.0),
            },
            2_000,
        )
        .unwrap();
    assert_eq!(updated.title_id.as_deref(), Some("movie:3"));
    assert_eq!(updated.info_hash.as_deref(), Some("abcdef0123456789"));
}

#[tokio::test]
async fn websocket_rejects_cross_origin_and_resyncs_after_lag() {
    let dir = std::env::temp_dir().join(format!("watchit-party-hardening-{}", uuid::Uuid::new_v4()));
    let context = Context::open(dir.clone()).unwrap();
    let party = Party::open(&context);
    let viewer = Viewer {
        profile: 1,
        admin: true,
        region: None,
    };
    let app = watchit_party::router(party).layer(Extension(viewer));
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let cross_origin_req = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(format!("ws://{addr}/api/party/ws"))
        .header("Host", addr.to_string())
        .header("Origin", "https://evil.example")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(())
        .unwrap();
    let err = tokio_tungstenite::connect_async(cross_origin_req).await.unwrap_err();
    match err {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 403);
        }
        other => panic!("expected 403 HTTP error, got {other:?}"),
    }

    let cross_room_req = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(format!("ws://{addr}/api/party/K9M-4XQ/ws?name=Bob"))
        .header("Host", addr.to_string())
        .header("Origin", "https://evil.example")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(())
        .unwrap();
    let err = tokio_tungstenite::connect_async(cross_room_req).await.unwrap_err();
    match err {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 403);
        }
        other => panic!("expected 403 HTTP error, got {other:?}"),
    }

    let same_origin_req = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(format!("ws://{addr}/api/party/ws"))
        .header("Host", addr.to_string())
        .header("Origin", format!("http://{addr}"))
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(())
        .unwrap();
    let (mut host_ws, _) = tokio_tungstenite::connect_async(same_origin_req).await.unwrap();
    let (mut guest_ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/api/party/ws")).await.unwrap();

    send_json(
        &mut host_ws,
        &ClientMessage::Create {
            mode: RoomMode::Local,
            name: "Alice".to_owned(),
            title_id: Some("movie:42".to_owned()),
            info_hash: None,
            duration: Some(500.0),
            anyone_can_control: false,
        },
    )
    .await;
    let ServerMessage::Joined { state, .. } = recv_json(&mut host_ws).await else {
        panic!("expected joined");
    };

    send_json(
        &mut guest_ws,
        &ClientMessage::Join {
            code: state.short_code,
            name: "Bob".to_owned(),
        },
    )
    .await;
    let _ = recv_json(&mut guest_ws).await;
    let _ = recv_json(&mut host_ws).await;

    for i in 1..=80 {
        send_json(
            &mut host_ws,
            &ClientMessage::Intent {
                action: IntentAction::Seek,
                pos: Some(f64::from(i)),
            },
        )
        .await;
    }

    let mut last_pos = 0.0;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    while last_pos < 80.0 && tokio::time::Instant::now() < deadline {
        if let Ok(ServerMessage::State { state }) =
            tokio::time::timeout(std::time::Duration::from_millis(500), recv_json(&mut guest_ws)).await
        {
            last_pos = state.anchor_pos;
        }
    }
    assert_eq!(last_pos, 80.0);

    let _ = host_ws.close(None).await;
    let _ = guest_ws.close(None).await;
    server.abort();
    context.background.stop();
    let _ = std::fs::remove_dir_all(dir);
}

async fn send_json<S>(ws: &mut S, message: &ClientMessage)
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::fmt::Debug,
{
    let text = serde_json::to_string(message).unwrap();
    ws.send(Message::Text(text.into())).await.unwrap();
}

async fn recv_json<S>(ws: &mut S) -> ServerMessage
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let frame = ws.next().await.unwrap().unwrap();
        if let Message::Text(text) = frame {
            return serde_json::from_str(&text).unwrap();
        }
    }
}
