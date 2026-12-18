use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use watchit_mobile_lib::embedded::join_startup;
use watchit_mobile_lib::network;
use watchit_mobile_lib::player::{
    build_load_payload, parse_state, parse_state_update, validate_media_url,
    validate_player_volume, validate_resize_mode, validate_speed, validate_subtitle_style,
};
use watchit_mobile_lib::system::{
    AndroidPermissions, PermissionStatus, StorageInfo, parse_permissions, parse_storage_info,
    store_pending_deep_link, take_pending_deep_link_value, validate_brightness,
    validate_haptic_kind, validate_permission_name, validate_volume,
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
fn validates_speed_and_resize_mode() {
    assert_eq!(validate_speed(1.0).unwrap(), 1.0);
    assert_eq!(validate_speed(0.25).unwrap(), 0.25);
    assert_eq!(validate_speed(4.0).unwrap(), 4.0);
    assert!(validate_speed(0.0).is_err());
    assert!(validate_speed(-1.0).is_err());
    assert!(validate_speed(5.0).is_err());
    assert!(validate_speed(f32::NAN).is_err());

    assert_eq!(validate_resize_mode("fit").unwrap(), "fit");
    assert_eq!(validate_resize_mode("zoom").unwrap(), "zoom");
    assert_eq!(validate_resize_mode("fill").unwrap(), "fill");
    assert!(validate_resize_mode("stretch").is_err());
}

#[test]
fn validates_subtitle_style_bounds() {
    let style = validate_subtitle_style(1.25, 0.75, 0.1).unwrap();
    assert_eq!(style.font_scale, 1.25);
    assert_eq!(style.bg_opacity, 0.75);
    assert_eq!(style.bottom_padding_fraction, 0.1);
    assert!(validate_subtitle_style(0.1, 0.5, 0.1).is_err());
    assert!(validate_subtitle_style(3.0, 0.5, 0.1).is_err());
    assert!(validate_subtitle_style(1.0, -0.1, 0.1).is_err());
    assert!(validate_subtitle_style(1.0, 1.5, 0.1).is_err());
    assert!(validate_subtitle_style(1.0, 0.5, 0.5).is_err());
    assert!(validate_subtitle_style(f32::NAN, 0.5, 0.1).is_err());
}

#[test]
fn validates_system_controls_and_storage_info() {
    assert_eq!(validate_brightness(-1.0).unwrap(), -1.0);
    assert_eq!(validate_brightness(0.0).unwrap(), 0.0);
    assert_eq!(validate_brightness(1.0).unwrap(), 1.0);
    assert!(validate_brightness(1.1).is_err());
    assert!(validate_brightness(f32::NAN).is_err());

    assert_eq!(validate_volume(0.0).unwrap(), 0.0);
    assert_eq!(validate_volume(0.6).unwrap(), 0.6);
    assert_eq!(validate_volume(1.0).unwrap(), 1.0);
    assert!(validate_volume(-0.1).is_err());
    assert!(validate_volume(1.2).is_err());
    assert!(validate_volume(f32::INFINITY).is_err());

    assert_eq!(validate_haptic_kind("light").unwrap(), "light");
    assert_eq!(validate_haptic_kind("medium").unwrap(), "medium");
    assert_eq!(validate_haptic_kind("heavy").unwrap(), "heavy");
    assert_eq!(validate_haptic_kind("long_press").unwrap(), "long_press");
    assert!(validate_haptic_kind("buzz").is_err());

    assert_eq!(validate_permission_name("notifications").unwrap(), "notifications");
    assert_eq!(validate_permission_name("install_updates").unwrap(), "install_updates");
    assert_eq!(
        validate_permission_name("battery_optimization").unwrap(),
        "battery_optimization"
    );
    assert!(validate_permission_name("camera").is_err());

    let perms = parse_permissions(
        r#"{"notifications":{"granted":false,"can_request":true},"install_updates":{"granted":true,"can_request":false},"battery_optimization":{"granted":false,"can_request":true}}"#,
    )
    .unwrap();
    assert_eq!(
        perms,
        AndroidPermissions {
            notifications: PermissionStatus {
                granted: false,
                can_request: true,
            },
            install_updates: PermissionStatus {
                granted: true,
                can_request: false,
            },
            battery_optimization: PermissionStatus {
                granted: false,
                can_request: true,
            },
        }
    );
    assert!(parse_permissions("{}").is_err());

    let info = parse_storage_info(r#"{"free_bytes":1024,"total_bytes":4096}"#).unwrap();
    assert_eq!(
        info,
        StorageInfo {
            free_bytes: 1024,
            total_bytes: 4096,
        }
    );
    assert!(parse_storage_info("{}").is_err());
}

#[test]
fn builds_load_payload_with_metadata_and_clamped_start() {
    let mut headers = HashMap::new();
    headers.insert("Authorization".into(), "Bearer token".into());
    let payload = build_load_payload(
        "http://127.0.0.1:8080/video.mkv",
        Some("Blade Runner".into()),
        Some("S01E01 - Pilot".into()),
        Some("https://example.com/poster.jpg".into()),
        Some("http://127.0.0.1:8080/subs.vtt".into()),
        Some(-500),
        Some(headers.clone()),
    )
    .unwrap();
    assert_eq!(payload.url, "http://127.0.0.1:8080/video.mkv");
    assert_eq!(payload.title, "Blade Runner");
    assert_eq!(payload.subtitle, "S01E01 - Pilot");
    assert_eq!(payload.artwork_url, "https://example.com/poster.jpg");
    assert_eq!(payload.subtitle_url, "http://127.0.0.1:8080/subs.vtt");
    assert_eq!(payload.start_position_ms, 0);
    assert_eq!(payload.headers, headers);

    assert!(
        build_load_payload(
            "http://127.0.0.1:8080/video.mkv",
            None,
            None,
            Some("javascript:alert(1)".into()),
            None,
            None,
            None,
        )
        .is_err()
    );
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
        "subtitle_offset_ms": -500,
        "resize_mode": "zoom",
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
    assert_eq!(state.subtitle_offset_ms, -500);
    assert_eq!(state.resize_mode, "zoom");
    assert_eq!(state.audio_tracks.len(), 1);
    assert_eq!(state.audio_tracks[0].channels, Some(6));
    assert_eq!(state.subtitle_tracks.len(), 1);

    let net = network::parse_state(r#"{"connected":true,"wifi":true,"cellular":false,"vpn":true}"#).unwrap();
    assert!(net.connected && net.wifi && net.vpn && !net.cellular);
}

#[test]
fn buffers_latest_deep_link_and_validates_player_volume() {
    store_pending_deep_link("   ".into());
    assert_eq!(take_pending_deep_link_value(), None);

    store_pending_deep_link("watchit://title/tt0111161".into());
    store_pending_deep_link("watchit://downloads".into());
    assert_eq!(
        take_pending_deep_link_value().as_deref(),
        Some("watchit://downloads")
    );
    assert_eq!(take_pending_deep_link_value(), None);

    assert_eq!(validate_player_volume(0.0).unwrap(), 0.0);
    assert_eq!(validate_player_volume(0.5).unwrap(), 0.5);
    assert_eq!(validate_player_volume(1.0).unwrap(), 1.0);
    assert!(validate_player_volume(-0.1).is_err());
    assert!(validate_player_volume(1.5).is_err());
    assert!(validate_player_volume(f32::NAN).is_err());
}

#[test]
fn parses_minimal_and_track_carrying_player_state_updates() {
    let tick_json = r#"{
        "active": true,
        "playing": true,
        "buffering": false,
        "ended": false,
        "position_ms": 12250,
        "duration_ms": 7200000,
        "buffered_ms": 48500,
        "speed": 1.0,
        "subtitle_offset_ms": 0,
        "resize_mode": "fit",
        "error": null
    }"#;
    let tick = parse_state_update(tick_json).unwrap();
    assert_eq!(tick.position_ms, 12250);
    assert_eq!(tick.audio_tracks, None);
    assert_eq!(tick.subtitle_tracks, None);
    let emitted = serde_json::to_string(&tick).unwrap();
    assert!(!emitted.contains("audio_tracks"));
    assert!(!emitted.contains("subtitle_tracks"));

    let cleared_json = r#"{
        "active": false,
        "playing": false,
        "buffering": false,
        "ended": false,
        "position_ms": 0,
        "duration_ms": 0,
        "buffered_ms": 0,
        "speed": 1.0,
        "error": null,
        "audio_tracks": [],
        "subtitle_tracks": []
    }"#;
    let cleared = parse_state_update(cleared_json).unwrap();
    assert_eq!(cleared.audio_tracks, Some(Vec::new()));
    assert_eq!(cleared.subtitle_tracks, Some(Vec::new()));
    let emitted_cleared = serde_json::to_string(&cleared).unwrap();
    assert!(emitted_cleared.contains("\"audio_tracks\":[]"));
    assert!(emitted_cleared.contains("\"subtitle_tracks\":[]"));
}

#[test]
fn joins_startup_concurrently_and_shuts_down_server_on_prepare_error() {
    tauri::async_runtime::block_on(async {
        let start = Instant::now();
        let port = join_startup(
            async {
                tokio::time::sleep(Duration::from_millis(80)).await;
                Ok(())
            },
            async {
                tokio::time::sleep(Duration::from_millis(80)).await;
                Ok(42000u16)
            },
            |_port| async {},
        )
        .await
        .unwrap();
        assert_eq!(port, 42000);
        assert!(start.elapsed() < Duration::from_millis(140));

        let shut_down = Arc::new(AtomicBool::new(false));
        let shut_down_flag = Arc::clone(&shut_down);
        let result = join_startup(
            async { Err("extract failed".to_string()) },
            async { Ok(42001u16) },
            move |_port| async move {
                shut_down_flag.store(true, Ordering::SeqCst);
            },
        )
        .await;
        assert_eq!(result, Err("extract failed".to_string()));
        assert!(shut_down.load(Ordering::SeqCst));
    });
}
