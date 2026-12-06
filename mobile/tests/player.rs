use std::collections::HashMap;

use watchit_mobile_lib::network;
use watchit_mobile_lib::player::{
    build_load_payload, parse_state, validate_media_url, validate_speed,
};

#[test]
fn validates_media_urls_and_rejects_bad_schemes() {
    assert!(validate_media_url("http://127.0.0.1:41234/api/stream/1").is_ok());
    assert!(validate_media_url("https://example.com/movie.mkv").is_ok());
    assert!(validate_media_url("file:///data/user/0/app.watchit.mobile/cache/v.mp4").is_ok());
    assert!(validate_media_url("content://media/external/video/media/42").is_ok());
    assert!(validate_media_url("").is_err());
    assert!(validate_media_url("javascript:alert(1)").is_err());
    assert!(validate_media_url("not-a-url").is_err());
}

#[test]
fn validates_speed_bounds() {
    assert_eq!(validate_speed(1.0).unwrap(), 1.0);
    assert_eq!(validate_speed(0.25).unwrap(), 0.25);
    assert_eq!(validate_speed(4.0).unwrap(), 4.0);
    assert!(validate_speed(0.0).is_err());
    assert!(validate_speed(-1.0).is_err());
    assert!(validate_speed(5.0).is_err());
    assert!(validate_speed(f32::NAN).is_err());
}

#[test]
fn builds_load_payload_with_clamped_start_and_headers() {
    let mut headers = HashMap::new();
    headers.insert("Authorization".into(), "Bearer token".into());
    let payload = build_load_payload(
        "http://127.0.0.1:8080/video.mkv",
        Some("Blade Runner".into()),
        Some("http://127.0.0.1:8080/subs.vtt".into()),
        Some(-500),
        Some(headers.clone()),
    )
    .unwrap();
    assert_eq!(payload.url, "http://127.0.0.1:8080/video.mkv");
    assert_eq!(payload.title, "Blade Runner");
    assert_eq!(payload.subtitle_url, "http://127.0.0.1:8080/subs.vtt");
    assert_eq!(payload.start_position_ms, 0);
    assert_eq!(payload.headers, headers);
}

#[test]
fn parses_player_and_network_state_snapshots() {
    let player_json = r#"{
        "active": true,
        "playing": true,
        "buffering": false,
        "ended": false,
        "position_ms": 12000,
        "duration_ms": 7200000,
        "buffered_ms": 48000,
        "speed": 1.25,
        "error": null,
        "audio_tracks": [
            {"id":"g0:t0","label":"English","language":"en","codec":"audio/eac3","channels":6,"selected":true}
        ],
        "subtitle_tracks": [
            {"id":"g1:t0","label":"English","language":"en","codec":"text/vtt","selected":false}
        ]
    }"#;
    let state = parse_state(player_json).unwrap();
    assert!(state.active && state.playing);
    assert_eq!(state.position_ms, 12000);
    assert_eq!(state.audio_tracks.len(), 1);
    assert_eq!(state.audio_tracks[0].channels, Some(6));
    assert_eq!(state.subtitle_tracks.len(), 1);

    let net = network::parse_state(r#"{"connected":true,"wifi":true,"cellular":false,"vpn":true}"#).unwrap();
    assert!(net.connected && net.wifi && net.vpn && !net.cellular);
}
