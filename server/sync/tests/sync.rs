use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use rusqlite::Connection;
use tokio::net::TcpListener;
use watchit_core::{Context, Db};
use watchit_sync::pairing::PairingPayload;
use watchit_sync::service::{PairRequest, SyncService};
use watchit_sync::state;
use watchit_sync::store::{self, SyncPeer, Transport};
use watchit_sync::transport::{self, LAN_PROBE_TIMEOUT};
use watchit_sync::{DownloadState, peer_router};

fn temp_dir(label: &str) -> PathBuf {
    let suffix = format!(
        "watchit-sync-test-{label}-{}-{}",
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

fn create_app_tables(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS profiles (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            created_at TEXT NOT NULL,
            is_admin INTEGER NOT NULL DEFAULT 0 CHECK (is_admin IN (0, 1)),
            avatar_seed INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS library_entries (
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            id TEXT NOT NULL,
            series_id TEXT,
            rating REAL,
            status TEXT,
            favorite INTEGER NOT NULL DEFAULT 0,
            recommended INTEGER NOT NULL DEFAULT 0,
            saved INTEGER NOT NULL DEFAULT 0,
            opened_at TEXT,
            position INTEGER,
            PRIMARY KEY (profile_id, id)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS watch_progress (
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            id TEXT NOT NULL,
            position_seconds REAL NOT NULL,
            duration_seconds REAL NOT NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (profile_id, id)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS season_ratings (
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            series_id TEXT NOT NULL,
            season INTEGER NOT NULL,
            rating REAL NOT NULL,
            PRIMARY KEY (profile_id, series_id, season)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS ranking_systems (
            profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            system TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS duel_results (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            first TEXT NOT NULL,
            second TEXT NOT NULL,
            score REAL NOT NULL
         );
         CREATE TABLE IF NOT EXISTS duel_skips (
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            first TEXT NOT NULL,
            second TEXT NOT NULL,
            PRIMARY KEY (profile_id, first, second)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS show_preferences (
            profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            series_id TEXT NOT NULL,
            audio_lang TEXT,
            subtitle_lang TEXT,
            subtitle_offset_ms INTEGER NOT NULL DEFAULT 0,
            playback_rate REAL NOT NULL DEFAULT 1.0,
            preferred_group TEXT,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (profile_id, series_id)
         ) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS followed_shows (
            series_id TEXT PRIMARY KEY,
            ahead_count INTEGER NOT NULL DEFAULT 2,
            quality_profile TEXT,
            created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS torrent_quality (
            profile_id INTEGER PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS torrent_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS transfers (
            info_hash TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            title_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            paused INTEGER NOT NULL,
            added_at INTEGER NOT NULL,
            last_used_at INTEGER NOT NULL,
            uploaded_bytes INTEGER NOT NULL,
            seeded_seconds INTEGER NOT NULL,
            trackers TEXT NOT NULL,
            error TEXT,
            picks TEXT NOT NULL,
            download_dir TEXT NOT NULL,
            notify_when_ready INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS transfer_files (
            info_hash TEXT NOT NULL REFERENCES transfers(info_hash) ON DELETE CASCADE,
            file_index INTEGER NOT NULL,
            name TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            title_id TEXT,
            PRIMARY KEY (info_hash, file_index)
         );",
    )
    .unwrap();
}

async fn spawn_peer_server(label: &str) -> (PathBuf, Context, SyncService, SocketAddr) {
    let dir = temp_dir(label);
    let context = Context::open(dir.clone()).unwrap();
    context.db.run_blocking(|conn| {
        create_app_tables(conn);
        Ok(())
    }).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let service = SyncService::open(&context, addr).unwrap();
    let app = peer_router(service.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = context.background.stopping();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).with_graceful_shutdown(stopping).await;
    });
    (dir, context, service, addr)
}

#[test]
fn pairing_payload_roundtrip_and_validation() {
    let payload = PairingPayload {
        v: 1,
        id: "pc-01".to_owned(),
        name: "Living Room PC".to_owned(),
        token: "secret-token-123".to_owned(),
        lan: vec!["http://192.168.1.50:4242".to_owned()],
        ts: Some("http://100.64.0.10:4242".to_owned()),
    };
    let encoded = payload.encode().unwrap();
    let decoded = PairingPayload::decode(&encoded).unwrap();
    assert_eq!(decoded, payload);

    assert!(PairingPayload::decode("not-valid-base64!!!").is_err());

    let bad_version = PairingPayload { v: 2, ..payload.clone() }.encode().unwrap();
    assert!(PairingPayload::decode(&bad_version).is_err());

    let empty_token = PairingPayload {
        token: "   ".to_owned(),
        ..payload
    }
    .encode()
    .unwrap();
    assert!(PairingPayload::decode(&empty_token).is_err());
}

#[test]
fn token_auth_and_revocation_rotates_token() {
    let dir = temp_dir("token-auth");
    let db = Db::open(&dir.join("watchit.sqlite")).unwrap();
    db.run_blocking(|conn| {
        store::create_tables(conn)?;
        let device = store::ensure_device(conn)?;
        let initial_token = device.pairing_token.clone();

        assert!(store::authenticate_peer_token(conn, "wrong-token", None, None)?.is_none());

        let authed = store::authenticate_peer_token(
            conn,
            &initial_token,
            Some("android-1"),
            Some("Pixel"),
        )?;
        assert_eq!(authed.as_deref(), Some("android-1"));

        let devices = store::list_paired_devices(conn)?;
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "android-1");
        assert_eq!(devices[0].name, "Pixel");

        assert!(store::revoke_paired_device(conn, "android-1")?);
        assert!(!store::revoke_paired_device(conn, "android-1")?);
        assert!(store::authenticate_peer_token(conn, &initial_token, None, None)?.is_none());

        let rotated = store::ensure_device(conn)?;
        assert_ne!(rotated.pairing_token, initial_token);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bidirectional_lww_sync_conflict_resolution_and_tombstones() {
    let pc_dir = temp_dir("lww-pc");
    let mobile_dir = temp_dir("lww-mobile");
    let pc_db = Db::open(&pc_dir.join("watchit.sqlite")).unwrap();
    let mobile_db = Db::open(&mobile_dir.join("watchit.sqlite")).unwrap();

    pc_db
        .run_blocking(|conn| {
            create_app_tables(conn);
            store::create_tables(conn)?;
            conn.execute(
                "INSERT INTO profiles (name, created_at, is_admin, avatar_seed) VALUES ('Alex', '2026-01-01T00:00:00Z', 1, 7)",
                [],
            )?;
            let profile_id: i64 = conn.query_row("SELECT id FROM profiles WHERE name = 'Alex'", [], |row| row.get(0))?;
            conn.execute(
                "INSERT INTO library_entries (profile_id, id, status, rating, favorite, saved)
                 VALUES (?1, 'tt0903747', 'watching', 5.0, 1, 1)",
                [profile_id],
            )?;
            conn.execute(
                "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at)
                 VALUES (?1, 'tt0903747:1:1', 120.0, 3000.0, '2026-01-01T00:02:00Z')",
                [profile_id],
            )?;
            conn.execute(
                "INSERT INTO show_preferences (profile_id, series_id, audio_lang, subtitle_lang, subtitle_offset_ms, playback_rate, updated_at)
                 VALUES (?1, 'tt0903747', 'eng', 'eng', -250, 1.25, 1000)",
                [profile_id],
            )?;
            conn.execute(
                "INSERT INTO followed_shows (series_id, ahead_count, quality_profile, created_at)
                 VALUES ('tt0903747', 3, 'balanced', 1000)",
                [],
            )?;
            conn.execute(
                "INSERT INTO ranking_systems (profile_id, system) VALUES (?1, 'duels')",
                [profile_id],
            )?;
            state::refresh_local_state(conn, 1000)?;
            Ok(())
        })
        .unwrap();

    mobile_db
        .run_blocking(|conn| {
            create_app_tables(conn);
            store::create_tables(conn)?;
            Ok(())
        })
        .unwrap();

    let (_, pc_initial) = pc_db.run_blocking(|conn| state::export_changes(conn, 0)).unwrap();
    let applied = mobile_db
        .run_blocking(|conn| state::apply_changes(conn, &pc_initial))
        .unwrap();
    assert!(applied >= 6);

    mobile_db
        .run_blocking(|conn| {
            let pos: f64 = conn.query_row(
                "SELECT position_seconds FROM watch_progress WHERE id = 'tt0903747:1:1'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(pos, 120.0);
            let rate: f64 = conn.query_row(
                "SELECT playback_rate FROM show_preferences WHERE series_id = 'tt0903747'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(rate, 1.25);
            let followed: i64 = conn.query_row(
                "SELECT ahead_count FROM followed_shows WHERE series_id = 'tt0903747'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(followed, 3);
            Ok(())
        })
        .unwrap();

    pc_db
        .run_blocking(|conn| {
            conn.execute(
                "UPDATE watch_progress SET position_seconds = 400.0, updated_at = '2026-01-01T00:05:00Z' WHERE id = 'tt0903747:1:1'",
                [],
            )?;
            state::refresh_local_state(conn, 2000)?;
            Ok(())
        })
        .unwrap();

    mobile_db
        .run_blocking(|conn| {
            conn.execute(
                "UPDATE watch_progress SET position_seconds = 950.0, updated_at = '2026-01-01T00:15:00Z' WHERE id = 'tt0903747:1:1'",
                [],
            )?;
            conn.execute("DELETE FROM followed_shows WHERE series_id = 'tt0903747'", [])?;
            state::refresh_local_state(conn, 3000)?;
            Ok(())
        })
        .unwrap();

    let mobile_changes = mobile_db
        .run_blocking(|conn| {
            let mut stmt = conn.prepare(
                "SELECT entity_type, entity_key, payload_json, updated_at, deleted_at FROM sync_state WHERE updated_at >= 3000",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(state::SyncRecord {
                        entity_type: row.get(0)?,
                        entity_key: row.get(1)?,
                        payload_json: row.get(2)?,
                        updated_at: row.get(3)?,
                        deleted_at: row.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .unwrap();

    let pc_changes = pc_db
        .run_blocking(|conn| {
            let mut stmt = conn.prepare(
                "SELECT entity_type, entity_key, payload_json, updated_at, deleted_at FROM sync_state WHERE updated_at >= 2000",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(state::SyncRecord {
                        entity_type: row.get(0)?,
                        entity_key: row.get(1)?,
                        payload_json: row.get(2)?,
                        updated_at: row.get(3)?,
                        deleted_at: row.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .unwrap();

    pc_db
        .run_blocking(|conn| {
            state::apply_changes(conn, &mobile_changes)?;
            let pos: f64 = conn.query_row(
                "SELECT position_seconds FROM watch_progress WHERE id = 'tt0903747:1:1'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(pos, 950.0);
            let followed_count: i64 = conn.query_row("SELECT COUNT(*) FROM followed_shows", [], |row| row.get(0))?;
            assert_eq!(followed_count, 0);
            Ok(())
        })
        .unwrap();

    mobile_db
        .run_blocking(|conn| {
            state::apply_changes(conn, &pc_changes)?;
            let pos: f64 = conn.query_row(
                "SELECT position_seconds FROM watch_progress WHERE id = 'tt0903747:1:1'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(pos, 950.0);
            let followed_count: i64 = conn.query_row("SELECT COUNT(*) FROM followed_shows", [], |row| row.get(0))?;
            assert_eq!(followed_count, 0);
            Ok(())
        })
        .unwrap();

    let delete_last_admin = vec![state::SyncRecord {
        entity_type: "profile".to_owned(),
        entity_key: "alex".to_owned(),
        payload_json: None,
        updated_at: 9999,
        deleted_at: Some(9999),
    }];
    pc_db
        .run_blocking(|conn| {
            state::apply_changes(conn, &delete_last_admin)?;
            let admins: i64 = conn.query_row("SELECT COUNT(*) FROM profiles WHERE is_admin = 1", [], |row| row.get(0))?;
            assert_eq!(admins, 1);
            Ok(())
        })
        .unwrap();

    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(mobile_dir);
}

#[test]
fn dismiss_continue_watching_propagates_tombstones_across_sync() {
    let pc_dir = temp_dir("dismiss-pc");
    let mobile_dir = temp_dir("dismiss-mobile");
    let pc_db = Db::open(&pc_dir.join("watchit.sqlite")).unwrap();
    let mobile_db = Db::open(&mobile_dir.join("watchit.sqlite")).unwrap();

    pc_db
        .run_blocking(|conn| {
            create_app_tables(conn);
            store::create_tables(conn)?;
            conn.execute(
                "INSERT INTO profiles (name, created_at, is_admin, avatar_seed) VALUES ('Sam', '2026-01-01T00:00:00Z', 1, 1)",
                [],
            )?;
            let pid: i64 = conn.query_row("SELECT id FROM profiles WHERE name = 'Sam'", [], |row| row.get(0))?;
            conn.execute(
                "INSERT INTO library_entries (profile_id, id, status) VALUES (?1, 'tt0133093', 'watching')",
                [pid],
            )?;
            conn.execute(
                "INSERT INTO watch_progress (profile_id, id, position_seconds, duration_seconds, updated_at)
                 VALUES (?1, 'tt0133093', 1500.0, 8160.0, '2026-01-01T00:25:00Z')",
                [pid],
            )?;
            state::refresh_local_state(conn, 1000)?;
            Ok(())
        })
        .unwrap();

    mobile_db
        .run_blocking(|conn| {
            create_app_tables(conn);
            store::create_tables(conn)?;
            Ok(())
        })
        .unwrap();

    let (_, initial) = pc_db.run_blocking(|conn| state::export_changes(conn, 0)).unwrap();
    mobile_db.run_blocking(|conn| state::apply_changes(conn, &initial)).unwrap();

    mobile_db
        .run_blocking(|conn| {
            conn.execute("DELETE FROM watch_progress WHERE id = 'tt0133093'", [])?;
            conn.execute("DELETE FROM library_entries WHERE id = 'tt0133093'", [])?;
            state::refresh_local_state(conn, 2000)?;
            Ok(())
        })
        .unwrap();

    let (_, tombstones) = mobile_db.run_blocking(|conn| state::export_changes(conn, 1500)).unwrap();
    assert!(tombstones.iter().any(|record| record.entity_type == "watch_progress" && record.deleted_at.is_some()));
    assert!(tombstones.iter().any(|record| record.entity_type == "library_entry" && record.deleted_at.is_some()));

    pc_db
        .run_blocking(|conn| {
            state::apply_changes(conn, &tombstones)?;
            let progress_count: i64 = conn.query_row("SELECT COUNT(*) FROM watch_progress WHERE id = 'tt0133093'", [], |row| row.get(0))?;
            let entry_count: i64 = conn.query_row("SELECT COUNT(*) FROM library_entries WHERE id = 'tt0133093'", [], |row| row.get(0))?;
            assert_eq!(progress_count, 0);
            assert_eq!(entry_count, 0);
            Ok(())
        })
        .unwrap();

    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(mobile_dir);
}

#[tokio::test]
async fn lan_first_tailscale_fallback_and_offline_degradation() {
    let (lan_dir, lan_ctx, _lan_svc, lan_addr) = spawn_peer_server("probe-lan").await;
    let (ts_dir, ts_ctx, _ts_svc, ts_addr) = spawn_peer_server("probe-ts").await;

    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_addr = dead_listener.local_addr().unwrap();
    let dead_app = axum::Router::new().fallback(|| async { StatusCode::SERVICE_UNAVAILABLE });
    let dead_server = tokio::spawn(async move {
        let _ = axum::serve(dead_listener, dead_app).await;
    });

    let client = reqwest::Client::new();
    let lan_url = format!("http://{lan_addr}");
    let ts_url = format!("http://{ts_addr}");
    let dead_url = format!("http://{dead_addr}");

    let both_reachable = SyncPeer {
        peer_id: "pc-1".to_owned(),
        name: "PC".to_owned(),
        token: "tok".to_owned(),
        lan_urls: vec![lan_url.clone()],
        tailscale_url: Some(ts_url.clone()),
        prefer_pc_on_lan: true,
        last_synced_at: None,
        active_transport: Transport::Offline,
        active_url: None,
    };
    let outcome = transport::probe_peer(&client, &both_reachable).await;
    assert_eq!(outcome.transport, Transport::Lan);
    assert_eq!(outcome.active_url.as_deref(), Some(lan_url.as_str()));

    let fallback_peer = SyncPeer {
        lan_urls: vec![dead_url.clone()],
        tailscale_url: Some(ts_url.clone()),
        ..both_reachable.clone()
    };
    let started = std::time::Instant::now();
    let outcome = transport::probe_peer(&client, &fallback_peer).await;
    assert_eq!(outcome.transport, Transport::Tailscale);
    assert_eq!(outcome.active_url.as_deref(), Some(ts_url.as_str()));
    assert!(started.elapsed() < LAN_PROBE_TIMEOUT + Duration::from_secs(2));

    let offline_peer = SyncPeer {
        lan_urls: vec![dead_url.clone()],
        tailscale_url: Some(dead_url),
        ..both_reachable
    };
    let outcome = transport::probe_peer(&client, &offline_peer).await;
    assert_eq!(outcome.transport, Transport::Offline);
    assert!(outcome.active_url.is_none());

    dead_server.abort();
    lan_ctx.background.stop();
    ts_ctx.background.stop();
    let _ = std::fs::remove_dir_all(lan_dir);
    let _ = std::fs::remove_dir_all(ts_dir);
}

#[tokio::test]
async fn pc_media_listing_range_streaming_and_client_download() {
    let (pc_dir, pc_ctx, _pc_svc, pc_addr) = spawn_peer_server("media-pc").await;
    let (client_dir, client_ctx, client_svc, _client_addr) = spawn_peer_server("media-client").await;

    let download_dir = pc_dir.join("downloads");
    std::fs::create_dir_all(&download_dir).unwrap();
    let content = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let file_path = download_dir.join("sample.mkv");
    std::fs::write(&file_path, content).unwrap();

    let info_hash = "0123456789abcdef0123456789abcdef01234567";
    let download_dir_str = download_dir.to_string_lossy().into_owned();
    let pc_device = pc_ctx
        .db
        .run_blocking(move |conn| {
            conn.execute(
                "INSERT INTO transfers (info_hash, name, title_id, kind, paused, added_at, last_used_at, uploaded_bytes, seeded_seconds, trackers, error, picks, download_dir, notify_when_ready)
                 VALUES (?1, 'Sample Show S01E02', 'tt1234567:1:2', 'torrent', 0, 100, 200, 0, 0, '[]', NULL, '[]', ?2, 0)",
                rusqlite::params![info_hash, download_dir_str],
            )?;
            conn.execute(
                "INSERT INTO transfer_files (info_hash, file_index, name, size_bytes, title_id)
                 VALUES (?1, 0, 'sample.mkv', ?2, 'tt1234567:1:2')",
                rusqlite::params![info_hash, content.len() as i64],
            )?;
            store::ensure_device(conn)
        })
        .unwrap();

    let pc_url = format!("http://{pc_addr}");
    let media_id = format!("{info_hash}:0");

    let http = reqwest::Client::new();
    let unauth = http.get(format!("{pc_url}/api/sync/media")).send().await.unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let list_resp = http
        .get(format!("{pc_url}/api/sync/media"))
        .header(header::AUTHORIZATION, format!("Bearer {}", pc_device.pairing_token))
        .send()
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let listed: watchit_sync::PcMediaResponse = list_resp.json().await.unwrap();
    assert!(listed.available);
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, media_id);
    assert_eq!(listed.items[0].imdb_id, "tt1234567");
    assert_eq!(listed.items[0].season, Some(1));
    assert_eq!(listed.items[0].episode, Some(2));
    assert_eq!(listed.items[0].size_bytes, content.len() as u64);
    assert!(listed.items[0].ready);

    let range_resp = http
        .get(format!("{pc_url}/api/sync/media/{media_id}/file"))
        .header(header::AUTHORIZATION, format!("Bearer {}", pc_device.pairing_token))
        .header(header::RANGE, "bytes=4-11")
        .send()
        .await
        .unwrap();
    assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        range_resp.headers().get(header::CONTENT_RANGE).unwrap(),
        &HeaderValue::from_str(&format!("bytes 4-11/{}", content.len())).unwrap()
    );
    let slice = range_resp.bytes().await.unwrap();
    assert_eq!(slice.as_ref(), &content[4..=11]);

    let status = client_svc
        .pair(PairRequest {
            pairing_code: None,
            peer_id: Some(pc_device.device_id),
            name: Some(pc_device.device_name),
            token: Some(pc_device.pairing_token),
            lan_urls: Some(vec![pc_url]),
            tailscale_url: None,
            prefer_pc_on_lan: Some(true),
        })
        .await
        .unwrap();
    assert!(status.paired);
    assert_eq!(status.transport, Transport::Lan);
    assert!(status.last_synced_at.is_some());

    let proxied = client_svc.proxy_pc_media().await.unwrap();
    assert!(proxied.available);
    assert_eq!(proxied.items.len(), 1);

    let mut range_headers = HeaderMap::new();
    range_headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
    let streamed = client_svc
        .proxy_pc_media_stream(media_id.clone(), axum::http::Method::GET, range_headers)
        .await
        .unwrap();
    assert_eq!(streamed.status(), StatusCode::PARTIAL_CONTENT);

    let mut changes = client_svc.subscribe_downloads();
    client_svc.start_pc_media_download(media_id.clone()).await.unwrap();
    let completed_path = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let downloads = client_svc.list_pc_media_downloads().downloads;
            if let Some(entry) = downloads.into_iter().find(|item| item.id == media_id)
                && entry.state == DownloadState::Completed
            {
                return entry.local_path;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
    .expect("PC media download timed out");
    let saved_path = completed_path.expect("PC media download did not complete");
    let saved_bytes = std::fs::read(&saved_path).unwrap();
    assert_eq!(saved_bytes.as_slice(), content);

    pc_ctx.background.stop();
    client_ctx.background.stop();
    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(client_dir);
}
