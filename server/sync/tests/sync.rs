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
fn upgrading_retires_shared_credentials_without_losing_new_pairings() {
    let mut conn = Connection::open_in_memory().unwrap();
    store::create_tables(&conn).unwrap();
    let old = store::ensure_device(&conn).unwrap().pairing_token;
    conn.execute(
        "INSERT INTO paired_devices (id, name, token_hash, lan_urls_json, created_at, last_seen_at)
         VALUES ('shared', 'Phone', ?1, '[]', 1, 1)",
        [store::hash_token(&old)],
    ).unwrap();
    store::create_tables(&conn).unwrap();
    assert!(store::authenticate_peer_token(&conn, &old, None, None).unwrap().is_none());
    assert!(store::enroll_device(&mut conn, &old, "shared", "Phone").is_err());
    let code = store::ensure_device(&conn).unwrap().pairing_token;
    let credential = store::enroll_device(&mut conn, &code, "first", "Phone").unwrap();
    store::create_tables(&conn).unwrap();
    let id = store::authenticate_peer_token(&conn, &credential, None, None).unwrap();
    assert_eq!(id.as_deref(), Some("first"));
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

        assert!(store::authenticate_peer_token(conn, &initial_token, None, None)?.is_none());
        let credential = store::enroll_device(conn, &initial_token, "android-1", "Pixel")?;
        assert!(store::authenticate_peer_token(conn, &credential, Some("android-2"), Some("Other"))?.is_none());
        let authed = store::authenticate_peer_token(
            conn,
            &credential,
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

        assert!(store::authenticate_peer_token(conn, &credential, None, None)?.is_none());
        assert!(store::enroll_device(conn, &initial_token, "android-1", "Pixel").is_err());
        let rotated = store::ensure_device(conn)?;
        assert_ne!(rotated.pairing_token, initial_token);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn two_phones_share_an_invitation_but_not_access() {
    let (dir, pc, service, addr) = spawn_peer_server("pair-pc").await;
    let (first_dir, first, phone, _) = spawn_peer_server("pair-first").await;
    let (second_dir, second, other, _) = spawn_peer_server("pair-second").await;
    let device = pc.db.run_blocking(|conn| store::ensure_device(conn)).unwrap();
    let code = PairingPayload {
        v: 1,
        id: device.device_id,
        name: "PC".into(),
        token: device.pairing_token,
        lan: vec![],
        ts: None,
    }.encode().unwrap();
    let request: PairRequest = serde_json::from_value(serde_json::json!({
        "pairing_code": code, "lan_urls": [format!("http://{addr}")]
    })).unwrap();
    assert!(phone.pair(request.clone()).await.unwrap().paired);
    assert!(other.pair(request.clone()).await.unwrap().paired);
    assert_eq!(service.list_paired_devices().await.unwrap().len(), 2);
    let id = phone.ping().await.unwrap().device_id;
    assert!(service.revoke_paired_device(id).await.unwrap());
    assert!(phone.sync_now().await.unwrap().last_error.is_some());
    assert!(other.sync_now().await.unwrap().last_error.is_none());
    phone.unpair().await.unwrap();
    assert!(phone.pair(request).await.is_err());
    assert!(!phone.status().await.unwrap().paired);
    assert_eq!(service.list_paired_devices().await.unwrap().len(), 1);
    for context in [&pc, &first, &second] {
        context.background.stop();
    }
    drop((service, phone, other, pc, first, second));
    for path in [dir, first_dir, second_dir] {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[tokio::test]
async fn delayed_probe_cannot_change_preferences_or_restore_pairing() {
    let (dir, pc, service, _) = spawn_peer_server("probe-pc").await;
    let (phone_dir, context, phone, _) = spawn_peer_server("probe-phone").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (arrived, mut requests) = tokio::sync::mpsc::channel(1);
    let app = peer_router(service).layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let arrived = arrived.clone();
            async move {
                if request.uri().path() == "/api/pairing/ping" {
                    let (resume, wait) = tokio::sync::oneshot::channel::<()>();
                    arrived.send(resume).await.unwrap();
                    let _ = wait.await;
                }
                next.run(request).await
            }
        },
    ));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let device = pc.db.run_blocking(|conn| store::ensure_device(conn)).unwrap();
    context.db.run_blocking(|conn| store::pair_peer(conn, &SyncPeer {
        peer_id: device.device_id,
        name: device.device_name,
        token: "old".into(),
        lan_urls: vec![format!("http://{addr}")],
        tailscale_url: None,
        prefer_pc_on_lan: true,
        last_synced_at: None,
        active_transport: Transport::Offline,
        active_url: None,
    })).unwrap();
    let probe = tokio::spawn({
        let phone = phone.clone();
        async move { phone.proxy_pc_media().await.unwrap() }
    });
    let resume = tokio::time::timeout(Duration::from_secs(5), requests.recv()).await.unwrap().unwrap();
    phone.update_config(watchit_sync::service::SyncConfigPatch {
        prefer_pc_on_lan: Some(false), lan_urls: None, tailscale_url: None,
    }).await.unwrap();
    resume.send(()).unwrap();
    let retry = tokio::time::timeout(Duration::from_secs(5), requests.recv()).await.unwrap().unwrap();
    assert!(!phone.status().await.unwrap().prefer_pc_on_lan);
    phone.unpair().await.unwrap();
    retry.send(()).unwrap();
    assert!(!probe.await.unwrap().available);
    assert!(!phone.status().await.unwrap().paired);
    let pair = tokio::spawn({
        let phone = phone.clone();
        let device = pc.db.run_blocking(|conn| store::ensure_device(conn)).unwrap();
        async move {
            phone.pair(PairRequest {
                pairing_code: None,
                peer_id: Some(device.device_id),
                name: Some(device.device_name),
                token: Some(device.pairing_token),
                lan_urls: Some(vec![format!("http://{addr}")]),
                tailscale_url: None,
                prefer_pc_on_lan: None,
            }).await
        }
    });
    let pending = tokio::time::timeout(Duration::from_secs(5), requests.recv()).await.unwrap().unwrap();
    phone.unpair().await.unwrap();
    drop(pending);
    assert!(pair.await.unwrap().is_err());
    assert!(!phone.status().await.unwrap().paired);
    server.abort();
    pc.background.stop();
    context.background.stop();
    drop((pc, context, phone));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(phone_dir);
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

    let (pc_revision, pc_initial) = pc_db.run_blocking(|conn| state::export_changes(conn, 0)).unwrap();
    let applied = mobile_db
        .run_blocking(|conn| state::apply_changes(conn, &pc_initial))
        .unwrap();
    assert!(applied >= 6);
    let (mobile_revision, _) = mobile_db.run_blocking(|conn| state::export_changes(conn, 0)).unwrap();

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

    let (_, mobile_changes) = mobile_db.run_blocking(|conn| state::export_changes(conn, mobile_revision)).unwrap();
    let (_, pc_changes) = pc_db.run_blocking(|conn| state::export_changes(conn, pc_revision)).unwrap();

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

#[tokio::test]
async fn edits_during_exchange_survive_restart_and_skewed_clocks() {
    let pc_dir = temp_dir("revision-pc");
    let pc = Context::open(pc_dir.clone()).unwrap();
    pc.db.run_blocking(|conn| {
        create_app_tables(conn);
        Ok(())
    }).unwrap();
    let phone_dir = temp_dir("revision-phone");
    let phone = Context::open(phone_dir.clone()).unwrap();
    phone.db.run_blocking(|conn| {
        create_app_tables(conn);
        conn.execute_batch(
            "INSERT INTO profiles VALUES (1, 'Sam', '2026-01-01', 1, 1);
             INSERT INTO watch_progress VALUES (1, 'first', 120, 900, '2026-01-01');
             INSERT INTO watch_progress VALUES (1, 'second', 60, 900, '2026-01-01');",
        )?;
        Ok(())
    }).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = SyncService::open(&pc, address).unwrap();
    let phone_service = SyncService::open(&phone, "127.0.0.1:0".parse().unwrap()).unwrap();
    let device = pc.db.run_blocking(|conn| store::ensure_device(conn)).unwrap();
    let editing = phone.paths.database();
    let attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let app = peer_router(service).layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let editing = editing.clone();
            let attempts = attempts.clone();
            async move {
                if request.uri().path() != "/api/sync/exchange" {
                    return next.run(request).await;
                }
                let attempt = attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if attempt == 1 {
                    return axum::response::IntoResponse::into_response(StatusCode::SERVICE_UNAVAILABLE);
                }
                let response = next.run(request).await;
                if attempt == 0 {
                    Connection::open(editing).unwrap().execute_batch(
                        "UPDATE watch_progress SET position_seconds = 250 WHERE id = 'first' AND position_seconds = 120;
                         DELETE FROM watch_progress WHERE id = 'second';",
                    ).unwrap();
                }
                response
            }
        },
    ));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let status = phone_service.pair(PairRequest {
        pairing_code: None,
        peer_id: Some(device.device_id),
        name: Some(device.device_name),
        token: Some(device.pairing_token),
        lan_urls: Some(vec![format!("http://{address}")]),
        tailscale_url: None,
        prefer_pc_on_lan: None,
    }).await.unwrap();
    assert_eq!(status.last_error, None);
    phone.background.stop();
    drop((phone_service, phone));
    let reopened = Context::open(phone_dir.clone()).unwrap();
    let service = SyncService::open(&reopened, "127.0.0.1:0".parse().unwrap()).unwrap();
    assert!(service.sync_now().await.unwrap().last_error.is_some());
    assert_eq!(service.sync_now().await.unwrap().last_error, None);
    pc.db.run_blocking(|conn| {
        let positions = conn.prepare("SELECT position_seconds FROM watch_progress ORDER BY id")?
            .query_map([], |row| row.get::<_, f64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(positions, vec![250.0]);
        conn.execute("UPDATE watch_progress SET position_seconds = 300", [])?;
        state::refresh_local_state(conn, 4_102_444_800_000)
    }).unwrap();
    reopened.db.run_blocking(|conn| {
        conn.execute("UPDATE sync_peers SET last_synced_at = 4102444800000", [])?;
        Ok(())
    }).unwrap();
    assert_eq!(service.sync_now().await.unwrap().last_error, None);
    reopened.db.run_blocking(|conn| {
        let position: f64 = conn.query_row("SELECT position_seconds FROM watch_progress", [], |row| row.get(0))?;
        assert_eq!(position, 300.0);
        conn.execute("DELETE FROM watch_progress", [])?;
        Ok(())
    }).unwrap();
    assert_eq!(service.sync_now().await.unwrap().last_error, None);
    pc.db.run_blocking(|conn| {
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM watch_progress", [], |row| row.get(0))?;
        assert_eq!(count, 0);
        Ok(())
    }).unwrap();
    server.abort();
    reopened.background.stop();
    pc.background.stop();
    drop((service, reopened, pc));
    let _ = std::fs::remove_dir_all(phone_dir);
    let _ = std::fs::remove_dir_all(pc_dir);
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
    let (before_dismiss, _) = mobile_db.run_blocking(|conn| state::export_changes(conn, 0)).unwrap();

    mobile_db
        .run_blocking(|conn| {
            conn.execute("DELETE FROM watch_progress WHERE id = 'tt0133093'", [])?;
            conn.execute("DELETE FROM library_entries WHERE id = 'tt0133093'", [])?;
            state::refresh_local_state(conn, 2000)?;
            Ok(())
        })
        .unwrap();

    let (_, tombstones) = mobile_db.run_blocking(|conn| state::export_changes(conn, before_dismiss)).unwrap();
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
        peer_id: _lan_svc.ping().await.unwrap().device_id,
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
        peer_id: _ts_svc.ping().await.unwrap().device_id,
        lan_urls: vec![lan_url, dead_url.clone()],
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
    let file_path = pc_dir.join("library.mkv");
    std::fs::write(download_dir.join("sample.srt"), b"1").unwrap();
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
                 VALUES (?1, 0, 'sample.mkv', ?2, 'tt1234567:1:2'), (?1, 1, 'sample.srt', 1, NULL)",
                rusqlite::params![info_hash, content.len() as i64],
            )?;
            conn.execute_batch("CREATE TABLE library_files (info_hash TEXT, file_index INTEGER, path TEXT)")?;
            conn.execute("INSERT INTO library_files VALUES (?1, 0, ?2)", rusqlite::params![info_hash, file_path.to_string_lossy()])?;
            store::ensure_device(conn)
        })
        .unwrap();

    let pc_url = format!("http://{pc_addr}");
    let media_id = format!("{info_hash}:0");

    let http = reqwest::Client::new();
    let unauth = http.get(format!("{pc_url}/api/sync/media")).send().await.unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let media_token = pc_ctx.db.run_blocking(|conn| {
        store::enroll_device(conn, &pc_device.pairing_token, "viewer", "Viewer")
    }).unwrap();
    let list_resp = http
        .get(format!("{pc_url}/api/sync/media"))
        .header(header::AUTHORIZATION, format!("Bearer {media_token}"))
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
        .header(header::AUTHORIZATION, format!("Bearer {media_token}"))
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
    assert_eq!(client_svc.pause_all_downloads(), 1);
    tokio::time::timeout(Duration::from_secs(5), async {
        while client_svc.list_pc_media_downloads().downloads[0].state != DownloadState::Paused {
            changes.changed().await.unwrap();
        }
    }).await.expect("Copy did not pause");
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

    let client_svc = SyncService::open(&client_ctx, _client_addr).unwrap();
    assert_eq!(client_svc.list_pc_media_downloads().downloads[0].state, DownloadState::Completed);
    client_svc.delete_pc_media_download(&media_id).unwrap();
    let original = client_ctx.paths.folder("offline_media").unwrap().join(format!("{info_hash}_0_sample.mkv"));
    std::fs::write(original, content).unwrap();
    let recovered = client_svc.start_pc_media_download(media_id.clone()).await.unwrap();
    assert_eq!(recovered.state, DownloadState::Completed);
    client_svc.unpair().await.unwrap();
    let reopened = SyncService::open(&client_ctx, _client_addr).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let phone = format!("http://{}", listener.local_addr().unwrap());
    let app = watchit_sync::router(reopened).layer(axum::Extension(watchit_core::Viewer {
        profile: 7,
        admin: false,
        region: None,
    }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let offline = http.get(format!("{phone}/api/sync/pc-media/downloads"))
        .send().await.unwrap().json::<watchit_sync::PcDownloadsResponse>().await.unwrap().downloads;
    assert_eq!(offline.len(), 1);
    assert_eq!(offline[0].state, DownloadState::Completed);
    let url = offline[0].stream_url.as_ref().unwrap();
    let (path, token) = url.split_once("?token=").unwrap();
    assert_eq!(client_ctx.tokens.verify(token, path), Some(7));
    let response = http.get(format!("{phone}{url}")).header(header::RANGE, "bytes=5-8").send().await.unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.bytes().await.unwrap().as_ref(), &content[5..9]);
    http.delete(format!("{phone}/api/sync/pc-media/{media_id}/download"))
        .send().await.unwrap().error_for_status().unwrap();
    server.abort();
    let reopened = SyncService::open(&client_ctx, _client_addr).unwrap();
    assert!(reopened.list_pc_media_downloads().downloads.is_empty());
    assert!(reopened.proxy_pc_media_stream(media_id, axum::http::Method::GET, HeaderMap::new()).await.is_err());

    pc_ctx.background.stop();
    client_ctx.background.stop();
    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(client_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn synced_profile_demotion_and_deletion_invalidate_warmed_caches_immediately_under_concurrent_reads() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::Router;
    use tokio::net::TcpListener;
    use watchit_profiles::Profiles;

    fn seed_session(conn: &rusqlite::Connection, profile_id: i64, raw_token: &str) {
        use sha2::{Digest, Sha256};

        let hash = hex::encode(Sha256::digest(raw_token.as_bytes()));
        conn.execute(
            "INSERT INTO sessions (token_hash, profile_id, created_at, last_used_at) VALUES (?1, ?2, 1000, 1000)",
            rusqlite::params![hash, profile_id],
        )
        .unwrap();
    }

    let pc_dir = temp_dir("sync-cache-pc");
    let phone_dir = temp_dir("sync-cache-phone");
    let pc_ctx = Context::open(pc_dir.clone()).unwrap();
    let phone_ctx = Context::open(phone_dir.clone()).unwrap();

    let pc_profiles = Profiles::open(&pc_ctx).unwrap();
    let phone_profiles = Profiles::open(&phone_ctx).unwrap();

    let pc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pc_addr = pc_listener.local_addr().unwrap();
    let pc_sync = SyncService::open(&pc_ctx, pc_addr)
        .unwrap()
        .with_profile_mutation_hook(Arc::new({
            let profiles = pc_profiles.clone();
            move || Box::new(profiles.begin_all_mutation())
        }));
    let pc_app: Router = watchit_sync::peer_router(pc_sync.clone());
    let pc_server = tokio::spawn(async move {
        axum::serve(pc_listener, pc_app).await.unwrap();
    });

    let phone_sync = SyncService::open(&phone_ctx, "127.0.0.1:0".parse().unwrap())
        .unwrap()
        .with_profile_mutation_hook(Arc::new({
            let profiles = phone_profiles.clone();
            move || Box::new(profiles.begin_all_mutation())
        }));

    pc_ctx
        .db
        .run_blocking(|conn| {
            conn.execute(
                "INSERT INTO profiles (name, created_at, is_admin, avatar_seed) VALUES
                 ('Alice', '2026-01-01T00:00:00Z', 1, 1),
                 ('Bob', '2026-01-01T00:00:01Z', 1, 2),
                 ('Carol', '2026-01-01T00:00:02Z', 1, 3)",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    let pairing = pc_sync.pairing_info().await.unwrap();
    let status = phone_sync
        .pair(PairRequest {
            pairing_code: Some(pairing.pairing_code),
            peer_id: None,
            name: None,
            token: None,
            lan_urls: Some(vec![format!("http://{pc_addr}")]),
            tailscale_url: None,
            prefer_pc_on_lan: Some(true),
        })
        .await
        .unwrap();
    assert!(status.paired);
    assert_eq!(status.last_error, None);

    let phone_bob_id: i64 = phone_ctx
        .db
        .run_blocking(|conn| {
            let id: i64 = conn.query_row("SELECT id FROM profiles WHERE name = 'Bob'", [], |row| row.get(0))?;
            seed_session(conn, id, "phone-bob-token");
            Ok(id)
        })
        .unwrap();

    let pc_carol_id: i64 = pc_ctx
        .db
        .run_blocking(|conn| {
            let id: i64 = conn.query_row("SELECT id FROM profiles WHERE name = 'Carol'", [], |row| row.get(0))?;
            seed_session(conn, id, "pc-carol-token");
            Ok(id)
        })
        .unwrap();

    assert_eq!(
        phone_profiles.session_viewer("phone-bob-token").await.unwrap().map(|v| (v.profile, v.admin)),
        Some((phone_bob_id, true))
    );
    assert_eq!(
        phone_profiles.viewer(phone_bob_id).await.unwrap().map(|v| (v.profile, v.admin)),
        Some((phone_bob_id, true))
    );
    assert_eq!(
        pc_profiles.session_viewer("pc-carol-token").await.unwrap().map(|v| (v.profile, v.admin)),
        Some((pc_carol_id, true))
    );
    assert_eq!(
        pc_profiles.viewer(pc_carol_id).await.unwrap().map(|v| (v.profile, v.admin)),
        Some((pc_carol_id, true))
    );

    pc_ctx
        .db
        .run_blocking(|conn| {
            conn.execute("UPDATE profiles SET is_admin = 0 WHERE name = 'Bob'", [])?;
            Ok(())
        })
        .unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let profiles = phone_profiles.clone();
        let stop = Arc::clone(&stop);
        readers.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let _ = profiles.session_viewer("phone-bob-token").await.unwrap();
                let _ = profiles.viewer(phone_bob_id).await.unwrap();
                tokio::task::yield_now().await;
            }
        }));
    }

    let status = phone_sync.sync_now().await.unwrap();
    assert_eq!(status.last_error, None);
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.await.unwrap();
    }

    assert_eq!(
        phone_profiles.session_viewer("phone-bob-token").await.unwrap().map(|v| v.admin),
        Some(false)
    );
    assert_eq!(phone_profiles.viewer(phone_bob_id).await.unwrap().map(|v| v.admin), Some(false));

    pc_ctx
        .db
        .run_blocking(|conn| {
            conn.execute("DELETE FROM profiles WHERE name = 'Bob'", [])?;
            Ok(())
        })
        .unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let profiles = phone_profiles.clone();
        let stop = Arc::clone(&stop);
        readers.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let _ = profiles.session_viewer("phone-bob-token").await.unwrap();
                let _ = profiles.viewer(phone_bob_id).await.unwrap();
                tokio::task::yield_now().await;
            }
        }));
    }

    let status = phone_sync.sync_now().await.unwrap();
    assert_eq!(status.last_error, None);
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.await.unwrap();
    }

    assert!(phone_profiles.session_viewer("phone-bob-token").await.unwrap().is_none());
    assert!(phone_profiles.viewer(phone_bob_id).await.unwrap().is_none());

    phone_ctx
        .db
        .run_blocking(|conn| {
            conn.execute("UPDATE profiles SET is_admin = 0 WHERE name = 'Carol'", [])?;
            Ok(())
        })
        .unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let profiles = pc_profiles.clone();
        let stop = Arc::clone(&stop);
        readers.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let _ = profiles.session_viewer("pc-carol-token").await.unwrap();
                let _ = profiles.viewer(pc_carol_id).await.unwrap();
                tokio::task::yield_now().await;
            }
        }));
    }

    let status = phone_sync.sync_now().await.unwrap();
    assert_eq!(status.last_error, None);
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.await.unwrap();
    }

    assert_eq!(
        pc_profiles.session_viewer("pc-carol-token").await.unwrap().map(|v| v.admin),
        Some(false)
    );
    assert_eq!(pc_profiles.viewer(pc_carol_id).await.unwrap().map(|v| v.admin), Some(false));

    phone_ctx
        .db
        .run_blocking(|conn| {
            conn.execute("DELETE FROM profiles WHERE name = 'Carol'", [])?;
            Ok(())
        })
        .unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let profiles = pc_profiles.clone();
        let stop = Arc::clone(&stop);
        readers.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                let _ = profiles.session_viewer("pc-carol-token").await.unwrap();
                let _ = profiles.viewer(pc_carol_id).await.unwrap();
                tokio::task::yield_now().await;
            }
        }));
    }

    let status = phone_sync.sync_now().await.unwrap();
    assert_eq!(status.last_error, None);
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.await.unwrap();
    }

    assert!(pc_profiles.session_viewer("pc-carol-token").await.unwrap().is_none());
    assert!(pc_profiles.viewer(pc_carol_id).await.unwrap().is_none());

    pc_server.abort();
    pc_ctx.background.stop();
    phone_ctx.background.stop();
    drop((pc_sync, phone_sync, pc_profiles, phone_profiles, pc_ctx, phone_ctx));
    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(phone_dir);
}

#[tokio::test]
async fn non_admin_is_forbidden_from_pairing_and_sync_admin_routes() {
    use axum::Extension;
    use watchit_core::Viewer;

    let dir = temp_dir("non-admin-routes");
    let ctx = Context::open(dir.clone()).unwrap();
    let sync = SyncService::open(&ctx, SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let guest = Viewer {
        profile: 2,
        admin: false,
        region: None,
    };
    let app = watchit_sync::router(sync.clone()).layer(Extension(guest));
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    assert_eq!(client.get(format!("{base}/api/pairing/info")).send().await.unwrap().status(), 403);
    assert_eq!(
        client.delete(format!("{base}/api/pairing/devices/dev-1")).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        client
            .post(format!("{base}/api/sync/pair"))
            .json(&serde_json::json!({ "pairing_code": "abc" }))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(client.delete(format!("{base}/api/sync/pair")).send().await.unwrap().status(), 403);
    assert_eq!(
        client
            .patch(format!("{base}/api/sync/config"))
            .json(&serde_json::json!({ "prefer_pc_on_lan": false }))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );

    server.abort();
    ctx.background.stop();
    drop((sync, ctx));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sync_cannot_demote_last_admin_and_preserves_multiple_duels_and_renames() {
    use watchit_sync::state::SyncRecord;

    let mut conn = Connection::open_in_memory().unwrap();
    store::create_tables(&conn).unwrap();
    create_app_tables(&conn);

    conn.execute(
        "INSERT INTO profiles (id, name, created_at, is_admin, avatar_seed)
         VALUES (1, 'Alice', '2026-01-01T00:00:00.123Z', 1, 7)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO library_entries (profile_id, id, status) VALUES (1, 'tt0133093', 'watched')",
        [],
    )
    .unwrap();

    let demote = SyncRecord {
        entity_type: "profile".into(),
        entity_key: "alice".into(),
        payload_json: Some(
            r#"{"name":"Alice","created_at":"2026-01-01T00:00:00.123Z","is_admin":false,"avatar_seed":9}"#.into(),
        ),
        updated_at: 999_999_999_999_999,
        deleted_at: None,
    };
    state::apply_changes(&mut conn, &[demote]).unwrap();
    let is_admin: i64 = conn
        .query_row("SELECT is_admin FROM profiles WHERE id = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(is_admin, 1);

    let rename_records = vec![
        SyncRecord {
            entity_type: "profile".into(),
            entity_key: "alice".into(),
            payload_json: None,
            updated_at: 999_999_999_999_999,
            deleted_at: Some(999_999_999_999_999),
        },
        SyncRecord {
            entity_type: "profile".into(),
            entity_key: "alicia".into(),
            payload_json: Some(
                r#"{"name":"Alicia","created_at":"2026-01-01T00:00:00.123Z","is_admin":true,"avatar_seed":9}"#.into(),
            ),
            updated_at: 999_999_999_999_999,
            deleted_at: None,
        },
    ];
    state::apply_changes(&mut conn, &rename_records).unwrap();
    let (id, name): (i64, String) = conn
        .query_row("SELECT id, name FROM profiles", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    assert_eq!(id, 1);
    assert_eq!(name, "Alicia");
    let entry_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM library_entries WHERE profile_id = 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(entry_count, 1);

    let mut peer = Connection::open_in_memory().unwrap();
    store::create_tables(&peer).unwrap();
    create_app_tables(&peer);

    conn.execute(
        "INSERT INTO duel_results (profile_id, first, second, score) VALUES (1, 'tt1', 'tt2', 1.0)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO duel_results (profile_id, first, second, score) VALUES (1, 'tt1', 'tt2', 0.5)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO duel_results (profile_id, first, second, score) VALUES (1, 'tt1', 'tt2', 1.0)",
        [],
    )
    .unwrap();

    let (_, exported) = state::export_changes(&mut conn, 0).unwrap();
    state::apply_changes(&mut peer, &exported).unwrap();

    let mut stmt = peer
        .prepare("SELECT score FROM duel_results WHERE first = 'tt1' AND second = 'tt2' ORDER BY id ASC")
        .unwrap();
    let scores: Vec<f64> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(scores, vec![1.0, 0.5, 1.0]);
}

#[tokio::test]
async fn sync_exchange_rejects_malformed_unknown_and_invalid_payloads_with_400() {
    use watchit_sync::state::SyncRecord;

    let (dir, ctx, sync, addr) = spawn_peer_server("exchange-validation").await;
    ctx.db
        .run_blocking(|conn| {
            create_app_tables(conn);
            conn.execute(
                "INSERT INTO profiles (id, name, created_at, is_admin, avatar_seed)
                 VALUES (1, 'Alice', '2026-01-01T00:00:00Z', 1, 1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let pairing_code = ctx
        .db
        .run_blocking(|conn| Ok(store::ensure_device(conn)?.pairing_token))
        .unwrap();
    let token = ctx
        .db
        .run_blocking(move |conn| store::enroll_device(conn, &pairing_code, "phone-val", "Phone"))
        .unwrap();

    let client = reqwest::Client::new();
    let url = format!("http://{addr}/api/sync/exchange");

    let cases: Vec<SyncRecord> = vec![
        SyncRecord {
            entity_type: "library_entry".into(),
            entity_key: "alice|tt1".into(),
            payload_json: Some("{not-json".into()),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "bogus".into(),
            entity_key: "x".into(),
            payload_json: Some("{}".into()),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "library_entry".into(),
            entity_key: "alice|tt1".into(),
            payload_json: Some(
                r#"{"profile":"Alice","id":"tt1","series_id":null,"rating":6.0,"status":"watched","favorite":false,"recommended":false,"saved":false,"opened_at":null,"position":null}"#.into(),
            ),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "library_entry".into(),
            entity_key: "alice|tt1".into(),
            payload_json: Some(
                r#"{"profile":"Alice","id":"tt1","series_id":null,"rating":null,"status":"invalid_status","favorite":false,"recommended":false,"saved":false,"opened_at":null,"position":null}"#.into(),
            ),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "watch_progress".into(),
            entity_key: "alice|tt1".into(),
            payload_json: Some(
                r#"{"profile":"Alice","id":"tt1","position_seconds":-5.0,"duration_seconds":100.0,"updated_at":"2026-01-01T00:00:00Z"}"#.into(),
            ),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "ranking_system".into(),
            entity_key: "alice".into(),
            payload_json: Some(r#"{"profile":"Alice","system":"bogus"}"#.into()),
            updated_at: 100,
            deleted_at: None,
        },
        SyncRecord {
            entity_type: "show_preferences".into(),
            entity_key: "alice|tt1".into(),
            payload_json: Some(
                r#"{"profile":"Alice","series_id":"tt1","audio_lang":null,"subtitle_lang":null,"subtitle_offset_ms":0,"playback_rate":99.0,"preferred_group":null,"updated_at":1}"#.into(),
            ),
            updated_at: 100,
            deleted_at: None,
        },
    ];

    for bad_record in cases {
        let response = client
            .post(&url)
            .bearer_auth(&token)
            .json(&serde_json::json!({
                "peer_id": "phone-val",
                "peer_name": "Phone",
                "revision": 1,
                "since_revision": 0,
                "changes": [bad_record],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 400);
    }

    let bogus_count: i64 = ctx
        .db
        .run_blocking(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM sync_state WHERE entity_type = 'bogus'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(bogus_count, 0);

    ctx.background.stop();
    drop((sync, ctx));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn enroll_rate_limits_expired_tokens_and_url_validation() {
    assert_eq!(
        watchit_sync::pairing::normalize_base_url("http://192.168.1.5:3000/"),
        Some("http://192.168.1.5:3000".into())
    );
    assert_eq!(watchit_sync::pairing::normalize_base_url("http://"), None);
    assert_eq!(watchit_sync::pairing::normalize_base_url("http://user:pass@127.0.0.1:3000"), None);
    assert_eq!(watchit_sync::pairing::normalize_base_url("http://127.0.0.1:3000/extra?q=1"), None);

    let mut conn = Connection::open_in_memory().unwrap();
    store::create_tables(&conn).unwrap();
    let device = store::ensure_device(&conn).unwrap();

    for _ in 0..4 {
        let err = store::enroll_device_for_client(&mut conn, "wrong", "d1", "Phone", "10.0.0.1").unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::UNAUTHORIZED);
    }
    let locked = store::enroll_device_for_client(&mut conn, "wrong", "d1", "Phone", "10.0.0.1").unwrap_err();
    assert_eq!(locked.status, axum::http::StatusCode::TOO_MANY_REQUESTS);
    assert!(locked.retry_after.is_some());

    let still_locked = store::enroll_device_for_client(&mut conn, &device.pairing_token, "d1", "Phone", "10.0.0.1").unwrap_err();
    assert_eq!(still_locked.status, axum::http::StatusCode::TOO_MANY_REQUESTS);

    conn.execute("DELETE FROM pairing_attempts", []).unwrap();
    conn.execute("UPDATE sync_device SET pairing_token_created_at = 1 WHERE id = 1", []).unwrap();
    let expired = store::enroll_device_for_client(&mut conn, &device.pairing_token, "d1", "Phone", "10.0.0.1").unwrap_err();
    assert_eq!(expired.status, axum::http::StatusCode::UNAUTHORIZED);

    let refreshed = store::ensure_fresh_pairing_token(&conn).unwrap();
    assert_ne!(refreshed.pairing_token, device.pairing_token);
    store::enroll_device_for_client(&mut conn, &refreshed.pairing_token, "d1", "Phone", "10.0.0.1").unwrap();
}
