use std::net::SocketAddr;
use std::path::PathBuf;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use watchit_core::{Db, SESSION_HEADER};
use watchit_server::{EmbeddedConfig, start_embedded};

fn temp_dir(label: &str) -> PathBuf {
    let suffix = format!(
        "watchit-embedded-test-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(suffix);
    std::fs::create_dir_all(&path).unwrap();
    path
}

async fn http_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    session: Option<&str>,
    body: &[u8],
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(content_type) = content_type {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if let Some(session) = session {
        head.push_str(&format!("{SESSION_HEADER}: {session}\r\n"));
    }
    if !body.is_empty() {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    if !body.is_empty() {
        stream.write_all(body).await.unwrap();
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let response_body = text.split_once("\r\n\r\n").map(|(_, body)| body.to_owned()).unwrap_or_default();
    (status, response_body)
}

async fn maintenance_server(dir: &std::path::Path) -> watchit_server::EmbeddedServer {
    start_embedded(EmbeddedConfig {
        data_dir: dir.to_path_buf(),
        port: 0,
        web_dir: None,
        ffmpeg_dir: None,
        torrent_port: None,
    })
    .await
    .unwrap()
}

async fn create_session(addr: SocketAddr) -> String {
    let content_type = Some("application/json");
    let (status, _) = http_request(addr, "POST", "/api/profiles", content_type, None, br#"{"name":"Demo"}"#).await;
    assert_eq!(status, 201);
    let (_, login) = http_request(addr, "POST", "/api/profiles/1/session", content_type, None, b"{}").await;
    serde_json::from_str::<serde_json::Value>(&login).unwrap()["token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn maintenance_clear_preserves_playback_and_library_titles() {
    use serde_json::Value;
    use std::fs;

    let dir = temp_dir("cache");
    let server = maintenance_server(&dir).await;
    let addr = server.addr;
    let token = create_session(addr).await;
    let session = Some(token.as_str());
    let key = "a".repeat(64);
    let playback = dir.join("playback/sessions/active");
    fs::create_dir_all(&playback).unwrap();
    fs::write(playback.join("video"), b"playing").unwrap();
    fs::write(dir.join("images").join(&key), b"poster").unwrap();
    let db = Db::open(&dir.join("watchit.sqlite")).unwrap();
    db.run_blocking(|conn| {
        conn.execute("INSERT INTO images (key, source_url, jitter, bytes, fetched_at) VALUES (?1, '', 0, 6, 1)", [&key])?;
        conn.execute(
            "INSERT INTO titles (id, kind, title, search, genres, anime, detail, updated_at, verified_at)
             VALUES ('tt1234567', 'movie', 'Sample', 'sample', '[]', 0, ?1, 1, 1)",
            [r#"{"synopsis":"Old details","cast":"","trailers":[],"director":"","source_url":""}"#],
        )?;
        conn.execute("INSERT INTO library_entries (id, profile_id, favorite) VALUES ('tt1234567', 1, 1)", [])?;
        Ok(())
    })
    .unwrap();
    drop(db);
    for expected_bytes in [6, 0] {
        let (status, body) = http_request(addr, "POST", "/api/cache/clear", None, session, &[]).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["freed_bytes"], expected_bytes);
    }
    let (_, body) = http_request(addr, "GET", "/api/cache", None, session, &[]).await;
    let usage: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(usage["image_bytes"], 0);
    assert_eq!(usage["image_count"], 0);
    assert_eq!(usage["metadata_count"], 0);
    let (_, body) = http_request(addr, "GET", "/api/titles/tt1234567", None, session, &[]).await;
    let result: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["title"]["title"], "Sample");
    assert_eq!(result["title"]["synopsis"], "");
    assert_eq!(result["freshness"]["stale"], true);
    assert_eq!(fs::read(playback.join("video")).unwrap(), b"playing");
    server.shutdown().await;
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn maintenance_restore_commits_library_and_live_settings_together_and_survives_restart() {
    use serde_json::{Value, json};

    let dir = temp_dir("restore");
    let server = maintenance_server(&dir).await;
    let addr = server.addr;
    let content_type = Some("application/json");
    let token = create_session(addr).await;
    let session = Some(token.as_str());
    let settings = |addr| async move {
        let (status, body) = http_request(addr, "GET", "/api/torrents/settings", None, session, &[]).await;
        assert_eq!(status, 200, "settings failed: {body}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let original = settings(addr).await;
    let (status, body) = http_request(addr, "GET", "/api/backup/export", None, session, &[]).await;
    assert_eq!(status, 200, "export failed: {body}");
    let mut backup: Value = serde_json::from_str(&body).unwrap();
    backup["settings"]["max_active"] = json!(7);
    backup["settings"]["download_dir"] = json!(dir.join("foreign"));
    let import = |backup: Value| async move {
        http_request(addr, "POST", "/api/backup/import", content_type, session, backup.to_string().as_bytes()).await.0
    };
    assert_eq!(import(backup.clone()).await, 200);
    let restored = settings(addr).await;
    assert_eq!(restored["max_active"], 7);
    assert_eq!(restored["download_dir"], original["download_dir"]);
    backup["settings"]["max_active"] = json!(0);
    assert_eq!(import(backup.clone()).await, 400);
    backup["settings"]["max_active"] = json!(9);
    backup["library"]["entries"] = json!([
        {"id":"tt1234567", "favorite":true, "recommended":false, "saved":false},
        {"id":"tt1234568", "favorite":true, "recommended":false, "saved":false, "rating":42}
    ]);
    assert_eq!(import(backup).await, 400);
    assert_eq!(settings(addr).await, restored);
    server.shutdown().await;
    let server = maintenance_server(&dir).await;
    assert_eq!(settings(server.addr).await, restored);
    let (_, body) = http_request(server.addr, "GET", "/api/backup/export", None, session, &[]).await;
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["library"]["entries"], json!([]));
    let (status, _) = http_request(server.addr, "POST", "/api/settings/reset", None, session, &[]).await;
    assert_eq!(status, 200);
    assert_eq!(settings(server.addr).await, original);
    server.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

fn minimal_torrent_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"d4:infod6:lengthi1024e4:name9:movie.mkv12:piece lengthi16384e6:pieces20:");
    bytes.extend_from_slice(&[0xAB; 20]);
    bytes.extend_from_slice(b"ee");
    bytes
}

#[tokio::test]
async fn embedded_server_serves_ping_and_qol_endpoints() {
    let dir = temp_dir("qol");
    let server = start_embedded(EmbeddedConfig {
        data_dir: dir.clone(),
        port: 0,
        web_dir: None,
        ffmpeg_dir: None,
        torrent_port: None,
    })
    .await
    .unwrap();

    assert!(server.port > 0);
    assert!(server.addr.ip().is_loopback());

    let (status, ping_body) = http_request(server.addr, "GET", "/api/pairing/ping", None, None, &[]).await;
    assert_eq!(status, 200, "ping failed: {ping_body}");
    assert!(ping_body.contains("\"device_id\""));
    assert!(ping_body.contains("\"device_name\""));

    let (status, pause_body) = http_request(server.addr, "POST", "/api/transfers/pause-all", None, None, &[]).await;
    assert_eq!(status, 200, "loopback pause-all failed: {pause_body}");
    assert!(pause_body.contains("\"total_paused\":0"));

    let (status, created) = http_request(
        server.addr,
        "POST",
        "/api/profiles",
        Some("application/json"),
        None,
        br#"{"name":"Alex"}"#,
    )
    .await;
    assert_eq!(status, 201, "create profile failed: {created}");

    let (status, signed_in) = http_request(
        server.addr,
        "POST",
        "/api/profiles/1/session",
        Some("application/json"),
        None,
        br#"{}"#,
    )
    .await;
    assert!(status == 200 || status == 201, "sign in failed ({status}): {signed_in}");
    let session = signed_in
        .split("\"token\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("missing session token")
        .to_owned();

    let db = Db::open(&dir.join("watchit.sqlite")).unwrap();
    db.run_blocking(|conn| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            "INSERT INTO titles (id, kind, title, search, genres, anime, detail, updated_at, verified_at)
             VALUES ('tt9900001', 'series', 'Test Show', 'test show', '[]', 0, '{}', ?1, ?1)",
            [now],
        )?;
        for ep in 1..=4 {
            let sql = format!(
                "INSERT INTO titles (id, kind, title, search, genres, anime, series_id, season, episode, detail, updated_at, verified_at)
                 VALUES ('tt9900001:1:{ep}', 'episode', 'Episode {ep}', 'episode {ep}', '[]', 0, 'tt9900001', 1, {ep}, '{{}}', {now}, {now})"
            );
            conn.execute_batch(&sql)?;
        }
        conn.execute(
            "INSERT OR REPLACE INTO import_jobs (key, state) VALUES ('episodes:tt9900001', ?1)",
            [format!(r#"{{"status":"done","completed_at":{now}}}"#)],
        )?;
        Ok(())
    })
    .unwrap();

    let (status, up_to_body) = http_request(
        server.addr,
        "POST",
        "/api/library/tt9900001/seasons/1/watched-up-to",
        Some("application/json"),
        Some(&session),
        br#"{"episode":2}"#,
    )
    .await;
    assert_eq!(status, 200, "watched-up-to failed: {up_to_body}");
    assert!(up_to_body.contains("\"marked_count\":2"));
    assert!(up_to_body.contains("\"episode_ids\":[\"tt9900001:1:1\",\"tt9900001:1:2\"]"));

    let (status, saved_body) = http_request(
        server.addr,
        "PUT",
        "/api/progress/tt9900001:1:3",
        Some("application/json"),
        Some(&session),
        br#"{"position_seconds":600,"duration_seconds":2400}"#,
    )
    .await;
    assert_eq!(status, 200, "save progress failed: {saved_body}");

    let (status, patch_body) = http_request(
        server.addr,
        "PATCH",
        "/api/library/tt9900001",
        Some("application/json"),
        Some(&session),
        br#"{"status":"watching"}"#,
    )
    .await;
    assert_eq!(status, 200, "patch watching failed: {patch_body}");

    let (status, continue_body) = http_request(
        server.addr,
        "GET",
        "/api/library/continue",
        None,
        Some(&session),
        &[],
    )
    .await;
    assert_eq!(status, 200, "continue watching failed: {continue_body}");
    assert!(continue_body.contains("\"id\":\"tt9900001\""));
    assert!(continue_body.contains("\"tt9900001:1:3\""));
    assert!(continue_body.contains("\"seasons\":1"));
    assert!(continue_body.contains("\"season_episodes\":4"));
    assert!(continue_body.contains("\"position_seconds\":600"));

    let (status, dismiss_body) = http_request(
        server.addr,
        "POST",
        "/api/progress/tt9900001/dismiss",
        None,
        Some(&session),
        &[],
    )
    .await;
    assert_eq!(status, 200, "dismiss failed: {dismiss_body}");
    assert!(dismiss_body.contains("\"previous_status\":\"watching\""));
    assert!(dismiss_body.contains("\"tt9900001:1:3\""));

    let (status, restore_body) = http_request(
        server.addr,
        "POST",
        "/api/progress/tt9900001/restore",
        Some("application/json"),
        Some(&session),
        br#"{"status":"watching","episode_progress":[{"id":"tt9900001:1:3","position_seconds":600,"duration_seconds":2400}]}"#,
    )
    .await;
    assert_eq!(status, 200, "restore failed: {restore_body}");
    assert!(restore_body.contains("\"status\":\"watching\""));

    let (status, magnet_body) = http_request(
        server.addr,
        "POST",
        "/api/transfers/magnet",
        Some("application/json"),
        Some(&session),
        br#"{"magnet":"magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Sample+Movie"}"#,
    )
    .await;
    assert_eq!(status, 200, "add magnet failed: {magnet_body}");
    assert!(magnet_body.contains("0123456789abcdef0123456789abcdef01234567"));

    let torrent_bytes = minimal_torrent_bytes();
    let (status, torrent_body) = http_request(
        server.addr,
        "POST",
        "/api/transfers/magnet",
        Some("application/x-bittorrent"),
        Some(&session),
        &torrent_bytes,
    )
    .await;
    assert_eq!(status, 200, "add raw torrent failed: {torrent_body}");
    assert!(torrent_body.contains("movie.mkv"));

    let (status, pause_after) = http_request(server.addr, "POST", "/api/transfers/pause-all", None, None, &[]).await;
    assert_eq!(status, 200, "pause-all after magnet failed: {pause_after}");
    assert!(pause_after.contains("\"paused_transfers\":2"));

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn maintenance_requires_admin_for_global_settings_and_accepts_large_backups() {
    let dir = temp_dir("maintenance-admin");
    let server = maintenance_server(&dir).await;
    let admin_session = create_session(server.addr).await;

    let (status, created_guest) = http_request(
        server.addr,
        "POST",
        "/api/profiles",
        Some("application/json"),
        Some(&admin_session),
        br#"{"name":"Guest"}"#,
    )
    .await;
    assert_eq!(status, 201, "create guest failed: {created_guest}");

    let (status, guest_login) = http_request(
        server.addr,
        "POST",
        "/api/profiles/2/session",
        Some("application/json"),
        None,
        br#"{}"#,
    )
    .await;
    assert!(status == 200 || status == 201, "guest login failed: {guest_login}");
    let guest_session = guest_login
        .split("\"token\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("missing guest session token")
        .to_owned();

    let (status, body) = http_request(
        server.addr,
        "POST",
        "/api/settings/reset",
        None,
        Some(&guest_session),
        &[],
    )
    .await;
    assert_eq!(status, 403, "guest should not reset settings: {body}");

    let settings_backup = br#"{"app":"watchit","format":1,"exported_at":1,"settings":{"max_active":2},"library":{}}"#;
    let (status, body) = http_request(
        server.addr,
        "POST",
        "/api/backup/import",
        Some("application/json"),
        Some(&guest_session),
        settings_backup,
    )
    .await;
    assert_eq!(status, 403, "guest should not import global settings: {body}");

    let library_only_backup = br#"{"app":"watchit","format":1,"exported_at":1,"settings":{},"library":{}}"#;
    let (status, body) = http_request(
        server.addr,
        "POST",
        "/api/backup/import",
        Some("application/json"),
        Some(&guest_session),
        library_only_backup,
    )
    .await;
    assert_eq!(status, 200, "guest should import own library: {body}");

    let (status, body) = http_request(
        server.addr,
        "POST",
        "/api/settings/reset",
        None,
        Some(&admin_session),
        &[],
    )
    .await;
    assert_eq!(status, 200, "admin should reset settings: {body}");

    let mut large_backup = Vec::with_capacity(2_500_000);
    large_backup.extend_from_slice(br#"{"app":"watchit","format":1,"exported_at":1,"settings":{},"library":{}}"#);
    large_backup.resize(2_500_000, b' ');
    let (status, body) = http_request(
        server.addr,
        "POST",
        "/api/backup/import",
        Some("application/json"),
        Some(&admin_session),
        &large_backup,
    )
    .await;
    assert_eq!(status, 200, "admin should import >2 MB backup: {body}");

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}
