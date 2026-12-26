use axum::http::StatusCode;
use rusqlite::Connection;

use crate::avatar;
use crate::pin::store as pin;
use crate::pin::types::Pin;
use crate::profile::ProfilePatch;
use crate::profile::store as profile;
use crate::session::store as session;
use crate::show_prefs::store as show_prefs;
use crate::show_prefs::types::{
    DEFAULT_PLAYBACK_RATE, MAX_PLAYBACK_RATE, MAX_SUBTITLE_OFFSET_MS, MIN_PLAYBACK_RATE, MIN_SUBTITLE_OFFSET_MS,
    ShowPreferencesPatch,
};

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

fn memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    let tables = [profile::TABLE, pin::TABLES, session::TABLE, avatar::TABLE, show_prefs::TABLE].concat();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(&tables).unwrap();
    conn
}

fn pin(digits: &str) -> Pin {
    Pin::try_from(digits.to_owned()).unwrap()
}

#[test]
fn first_profile_is_admin_and_names_are_case_insensitive_unique() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "  Alice  ").unwrap();
    assert_eq!(alice.name, "Alice");
    assert!(alice.is_admin);

    let bob = profile::create(&mut conn, "Bob").unwrap();
    assert!(!bob.is_admin);

    let duplicate = profile::create(&mut conn, "aLiCe").err().unwrap();
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);

    let control = profile::create(&mut conn, "bad\nname").err().unwrap();
    assert_eq!(control.status, StatusCode::BAD_REQUEST);

    let too_long = profile::create(&mut conn, &"x".repeat(profile::NAME_LIMIT + 1)).err().unwrap();
    assert_eq!(too_long.status, StatusCode::BAD_REQUEST);
}

#[test]
fn cannot_delete_or_demote_last_admin_until_another_admin_exists() {
    let mut conn = memory_db();
    let admin = profile::create(&mut conn, "Admin").unwrap();

    let delete_last = profile::delete(&mut conn, admin.id, "Admin").err().unwrap();
    assert_eq!(delete_last.status, StatusCode::BAD_REQUEST);

    let guest = profile::create(&mut conn, "Guest").unwrap();
    let demote_only = profile::update(
        &mut conn,
        admin.id,
        &ProfilePatch {
            name: None,
            is_admin: Some(false),
            region: None,
        },
    )
    .err()
    .unwrap();
    assert_eq!(demote_only.status, StatusCode::BAD_REQUEST);

    let delete_only_admin = profile::delete(&mut conn, admin.id, "Admin").err().unwrap();
    assert_eq!(delete_only_admin.status, StatusCode::BAD_REQUEST);

    let promoted = profile::update(
        &mut conn,
        guest.id,
        &ProfilePatch {
            name: None,
            is_admin: Some(true),
            region: None,
        },
    )
    .unwrap();
    assert!(promoted.is_admin);

    let demoted = profile::update(
        &mut conn,
        admin.id,
        &ProfilePatch {
            name: None,
            is_admin: Some(false),
            region: None,
        },
    )
    .unwrap();
    assert!(!demoted.is_admin);

    let remaining = profile::delete(&mut conn, admin.id, "Admin").unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, guest.id);
}

#[test]
fn pin_lockout_escalates_and_resets_across_profile_and_client_scopes() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();
    let bob = profile::create(&mut conn, "Bob").unwrap();
    let right = pin("2468");
    let wrong = pin("0000");

    pin::check(&conn, alice.id, None, "10.0.0.1").unwrap();
    pin::set(&conn, alice.id, Some(&right)).unwrap();
    pin::set(&conn, bob.id, Some(&right)).unwrap();

    let missing = pin::check(&conn, alice.id, None, "10.0.0.1").unwrap_err();
    assert_eq!(missing.status, StatusCode::FORBIDDEN);

    for _ in 0..4 {
        let error = pin::check(&conn, alice.id, Some(&wrong), "10.0.0.1").unwrap_err();
        assert_eq!(error.status, StatusCode::FORBIDDEN);
    }

    let fifth = pin::check(&conn, alice.id, Some(&wrong), "10.0.0.1").unwrap_err();
    assert_eq!(fifth.status, StatusCode::TOO_MANY_REQUESTS);

    let locked_right_pin = pin::check(&conn, alice.id, Some(&right), "10.0.0.2").unwrap_err();
    assert_eq!(locked_right_pin.status, StatusCode::TOO_MANY_REQUESTS);

    let locked_same_client = pin::check(&conn, bob.id, Some(&right), "10.0.0.1").unwrap_err();
    assert_eq!(locked_same_client.status, StatusCode::TOO_MANY_REQUESTS);

    pin::check(&conn, bob.id, Some(&right), "10.0.0.2").unwrap();

    pin::set(&conn, alice.id, None).unwrap();
    pin::check(&conn, alice.id, None, "10.0.0.2").unwrap();

    let reset_pin = pin("1357");
    pin::set(&conn, alice.id, Some(&right)).unwrap();
    for _ in 0..5 {
        let _ = pin::check(&conn, alice.id, Some(&wrong), "10.0.0.9");
    }
    assert_eq!(
        pin::check(&conn, alice.id, Some(&right), "10.0.0.9").unwrap_err().status,
        StatusCode::TOO_MANY_REQUESTS
    );
    pin::set(&conn, alice.id, Some(&reset_pin)).unwrap();
    pin::check(&conn, alice.id, Some(&reset_pin), "10.0.0.9").unwrap();
}

#[test]
fn sessions_are_isolated_per_profile_and_revocation_keeps_current() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();
    let bob = profile::create(&mut conn, "Bob").unwrap();

    let alice_keep = session::create(&conn, alice.id).unwrap();
    let alice_other = session::create(&conn, alice.id).unwrap();
    let bob_token = session::create(&conn, bob.id).unwrap();

    assert_eq!(session::viewer(&conn, &alice_keep).unwrap().map(|v| (v.profile, v.admin)), Some((alice.id, true)));
    assert_eq!(session::viewer(&conn, &alice_other).unwrap().map(|v| (v.profile, v.admin)), Some((alice.id, true)));
    assert_eq!(session::viewer(&conn, &bob_token).unwrap().map(|v| (v.profile, v.admin)), Some((bob.id, false)));

    session::revoke(&conn, alice.id, Some(&alice_keep)).unwrap();
    assert_eq!(session::viewer(&conn, &alice_keep).unwrap().map(|v| v.profile), Some(alice.id));
    assert!(session::viewer(&conn, &alice_other).unwrap().is_none());
    assert_eq!(session::viewer(&conn, &bob_token).unwrap().map(|v| v.profile), Some(bob.id));

    profile::delete(&mut conn, bob.id, "Bob").unwrap();
    assert!(session::viewer(&conn, &bob_token).unwrap().is_none());
    assert_eq!(session::viewer(&conn, &alice_keep).unwrap().map(|v| v.profile), Some(alice.id));
}

#[test]
fn seeded_profile_operations_always_preserve_an_admin() {
    let mut conn = memory_db();
    let mut rng = Rng(0x5EED_CAFE_1234_5678);
    let mut next_name = 0usize;

    for _ in 0..120 {
        let profiles = profile::list(&conn).unwrap();
        if profiles.is_empty() || (profiles.len() < 6 && rng.below(3) == 0) {
            next_name += 1;
            let created = profile::create(&mut conn, &format!("User{next_name}")).unwrap();
            let _ = session::create(&conn, created.id).unwrap();
        } else {
            let target = &profiles[rng.below(profiles.len())];
            match rng.below(3) {
                0 => {
                    let _ = profile::update(
                        &mut conn,
                        target.id,
                        &ProfilePatch {
                            name: None,
                            is_admin: Some(!target.is_admin),
                            region: None,
                        },
                    );
                }
                1 => {
                    let _ = profile::delete(&mut conn, target.id, &target.name);
                }
                _ => {
                    let _ = session::revoke(&conn, target.id, None);
                }
            }
        }
        let after = profile::list(&conn).unwrap();
        assert!(!after.is_empty());
        assert!(after.iter().any(|item| item.is_admin));
    }
}

#[test]
fn avatar_version_tracks_updates_and_deletes_without_loading_blob() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();

    assert_eq!(avatar::store::version(&conn, alice.id).unwrap(), None);
    avatar::store::put(&conn, alice.id, b"webp-1").unwrap();
    let first = avatar::store::version(&conn, alice.id).unwrap();
    assert!(first.is_some());

    let loaded = avatar::store::get(&conn, alice.id).unwrap().unwrap();
    assert_eq!(Some(loaded.updated_at), first);
    assert_eq!(loaded.image, b"webp-1");

    avatar::store::delete(&conn, alice.id).unwrap();
    assert_eq!(avatar::store::version(&conn, alice.id).unwrap(), None);
}

#[test]
fn show_prefs_upsert_partial_patch_and_clear_fields() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();

    let defaults = show_prefs::get(&conn, alice.id, "tt0944947").unwrap();
    assert_eq!(defaults.series_id, "tt0944947");
    assert_eq!(defaults.audio_lang, None);
    assert_eq!(defaults.subtitle_lang, None);
    assert_eq!(defaults.subtitle_offset_ms, 0);
    assert_eq!(defaults.playback_rate, DEFAULT_PLAYBACK_RATE);
    assert_eq!(defaults.preferred_group, None);
    assert_eq!(defaults.updated_at, 0);

    let created = show_prefs::update(
        &mut conn,
        alice.id,
        "tt0944947:1:1",
        &ShowPreferencesPatch {
            audio_lang: Some(Some("jpn".into())),
            subtitle_lang: Some(Some("eng".into())),
            subtitle_offset_ms: Some(-250),
            playback_rate: Some(1.25),
            preferred_group: Some(Some("SubsPlease".into())),
        },
    )
    .unwrap();
    assert_eq!(created.series_id, "tt0944947");
    assert_eq!(created.audio_lang.as_deref(), Some("jpn"));
    assert_eq!(created.subtitle_lang.as_deref(), Some("eng"));
    assert_eq!(created.subtitle_offset_ms, -250);
    assert_eq!(created.playback_rate, 1.25);
    assert_eq!(created.preferred_group.as_deref(), Some("SubsPlease"));
    assert!(created.updated_at > 0);

    let partial = ShowPreferencesPatch {
        subtitle_lang: Some(None),
        playback_rate: Some(1.5),
        ..ShowPreferencesPatch::default()
    };
    let updated = show_prefs::update(&mut conn, alice.id, "tt0944947", &partial).unwrap();
    assert_eq!(updated.audio_lang.as_deref(), Some("jpn"));
    assert_eq!(updated.subtitle_lang, None);
    assert_eq!(updated.subtitle_offset_ms, -250);
    assert_eq!(updated.playback_rate, 1.5);
    assert_eq!(updated.preferred_group.as_deref(), Some("SubsPlease"));

    let reloaded = show_prefs::get(&conn, alice.id, "tt0944947:2:5").unwrap();
    assert_eq!(reloaded, updated);
}

#[test]
fn show_prefs_clamp_bounds_and_reject_invalid_inputs() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();

    let high = show_prefs::update(
        &mut conn,
        alice.id,
        "tt100",
        &ShowPreferencesPatch {
            subtitle_offset_ms: Some(99_999),
            playback_rate: Some(9.0),
            ..ShowPreferencesPatch::default()
        },
    )
    .unwrap();
    assert_eq!(high.subtitle_offset_ms, MAX_SUBTITLE_OFFSET_MS);
    assert_eq!(high.playback_rate, MAX_PLAYBACK_RATE);

    let low = show_prefs::update(
        &mut conn,
        alice.id,
        "tt100",
        &ShowPreferencesPatch {
            subtitle_offset_ms: Some(-99_999),
            playback_rate: Some(0.1),
            ..ShowPreferencesPatch::default()
        },
    )
    .unwrap();
    assert_eq!(low.subtitle_offset_ms, MIN_SUBTITLE_OFFSET_MS);
    assert_eq!(low.playback_rate, MIN_PLAYBACK_RATE);

    let nan = show_prefs::update(
        &mut conn,
        alice.id,
        "tt100",
        &ShowPreferencesPatch {
            playback_rate: Some(f32::NAN),
            ..ShowPreferencesPatch::default()
        },
    )
    .unwrap_err();
    assert_eq!(nan.status, StatusCode::BAD_REQUEST);

    let empty_series = show_prefs::get(&conn, alice.id, "   ").unwrap_err();
    assert_eq!(empty_series.status, StatusCode::BAD_REQUEST);
}

#[test]
fn show_prefs_are_isolated_per_profile_and_cascade_on_delete() {
    let mut conn = memory_db();
    let alice = profile::create(&mut conn, "Alice").unwrap();
    let bob = profile::create(&mut conn, "Bob").unwrap();

    show_prefs::update(
        &mut conn,
        alice.id,
        "tt500",
        &ShowPreferencesPatch {
            audio_lang: Some(Some("jpn".into())),
            subtitle_offset_ms: Some(300),
            ..ShowPreferencesPatch::default()
        },
    )
    .unwrap();
    show_prefs::update(
        &mut conn,
        bob.id,
        "tt500",
        &ShowPreferencesPatch {
            audio_lang: Some(Some("eng".into())),
            subtitle_offset_ms: Some(-150),
            ..ShowPreferencesPatch::default()
        },
    )
    .unwrap();

    let alice_prefs = show_prefs::get(&conn, alice.id, "tt500").unwrap();
    let bob_prefs = show_prefs::get(&conn, bob.id, "tt500").unwrap();
    assert_eq!(alice_prefs.audio_lang.as_deref(), Some("jpn"));
    assert_eq!(alice_prefs.subtitle_offset_ms, 300);
    assert_eq!(bob_prefs.audio_lang.as_deref(), Some("eng"));
    assert_eq!(bob_prefs.subtitle_offset_ms, -150);

    profile::delete(&mut conn, bob.id, "Bob").unwrap();
    let remaining: i64 = conn
        .query_row("SELECT COUNT(*) FROM show_preferences", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining, 1);
    assert_eq!(show_prefs::get(&conn, alice.id, "tt500").unwrap().audio_lang.as_deref(), Some("jpn"));
}

struct TempDataDir(std::path::PathBuf);

impl TempDataDir {
    fn new(label: &str) -> Self {
        let nonce: u64 = rand::random();
        let path = std::env::temp_dir().join(format!("watchit-profiles-test-{label}-{nonce:x}"));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.clone()
    }
}

impl Drop for TempDataDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn session_headers(token: &str) -> axum::http::HeaderMap {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(watchit_core::SESSION_HEADER, token.parse().unwrap());
    headers
}

#[test]
fn viewer_cache_expires_entries_evicts_at_capacity_and_rejects_stale_stores() {
    use std::time::{Duration, Instant};

    use watchit_core::Viewer;

    use crate::cache::{LookupResult, ViewerCache};

    let cache = ViewerCache::with_ttl_and_capacity(Duration::from_secs(30), 2);
    let base = Instant::now();
    let digest_a = [1u8; 32];
    let digest_b = [2u8; 32];
    let digest_c = [3u8; 32];
    let viewer_a = Viewer { profile: 1, admin: true, region: None };
    let viewer_b = Viewer { profile: 2, admin: false, region: None };
    let viewer_c = Viewer { profile: 3, admin: false, region: None };

    let LookupResult::Miss { generation } = cache.lookup_session(&digest_a, base) else {
        panic!("expected initial miss");
    };
    cache.store_session(digest_a, viewer_a, generation, base);

    assert!(matches!(
        cache.lookup_session(&digest_a, base + Duration::from_secs(29)),
        LookupResult::Hit(v) if v.profile == 1 && v.admin
    ));
    assert!(matches!(
        cache.lookup_session(&digest_a, base + Duration::from_secs(30)),
        LookupResult::Miss { .. }
    ));

    let LookupResult::Miss { generation } = cache.lookup_session(&digest_a, base) else {
        panic!("expected miss after expiry eviction");
    };
    cache.store_session(digest_a, viewer_a, generation, base);
    let LookupResult::Miss { generation } = cache.lookup_session(&digest_b, base + Duration::from_secs(1)) else {
        panic!("expected miss for b");
    };
    cache.store_session(digest_b, viewer_b, generation, base + Duration::from_secs(1));
    let LookupResult::Miss { generation } = cache.lookup_session(&digest_c, base + Duration::from_secs(2)) else {
        panic!("expected miss for c");
    };
    cache.store_session(digest_c, viewer_c, generation, base + Duration::from_secs(2));

    assert!(matches!(
        cache.lookup_session(&digest_a, base + Duration::from_secs(2)),
        LookupResult::Miss { .. }
    ));
    assert!(matches!(
        cache.lookup_session(&digest_b, base + Duration::from_secs(2)),
        LookupResult::Hit(v) if v.profile == 2
    ));
    assert!(matches!(
        cache.lookup_session(&digest_c, base + Duration::from_secs(2)),
        LookupResult::Hit(v) if v.profile == 3
    ));

    let LookupResult::Miss { generation: stale_gen } = cache.lookup_session(&digest_a, base + Duration::from_secs(2)) else {
        panic!("expected miss");
    };
    let guard = cache.begin_token_mutation(digest_a);
    let LookupResult::Miss { generation: during_gen } = cache.lookup_session(&digest_a, base + Duration::from_secs(2)) else {
        panic!("expected miss during mutation");
    };
    cache.store_session(digest_a, viewer_a, during_gen, base + Duration::from_secs(2));
    assert!(matches!(
        cache.lookup_session(&digest_a, base + Duration::from_secs(2)),
        LookupResult::Miss { .. }
    ));
    drop(guard);

    cache.store_session(digest_a, viewer_a, stale_gen, base + Duration::from_secs(2));
    cache.store_session(digest_a, viewer_a, during_gen, base + Duration::from_secs(2));
    assert!(matches!(
        cache.lookup_session(&digest_a, base + Duration::from_secs(2)),
        LookupResult::Miss { .. }
    ));
}

#[test]
fn profiles_cache_invalidates_immediately_on_logout_switch_revoke_update_delete_and_restore() {
    use std::net::SocketAddr;

    use axum::extract::{ConnectInfo, State};
    use axum::http::HeaderMap;
    use watchit_core::{Context, JsonBody, Viewer};

    use crate::Profiles;
    use crate::pin::{self, PinChange, SignIn};
    use crate::profile::{self as profile_mod, DeleteProfile};
    use crate::session as session_mod;
    use crate::target::ProfileId;

    let dir = TempDataDir::new("invalidation");
    let context = Context::open(dir.path()).unwrap();
    let profiles = Profiles::open(&context).unwrap();
    let client: SocketAddr = "127.0.0.1:41000".parse().unwrap();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let (alice, bob) = context
            .db
            .run(|conn| {
                let alice = profile::create(conn, "Alice")?;
                let bob = profile::create(conn, "Bob")?;
                Ok((alice, bob))
            })
            .await
            .unwrap();

        let (_, axum::Json(alice_session_1)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            HeaderMap::new(),
            ProfileId(alice.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();
        let (_, axum::Json(alice_session_2)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            HeaderMap::new(),
            ProfileId(alice.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();
        let (_, axum::Json(bob_session)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            HeaderMap::new(),
            ProfileId(bob.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();

        let alice_viewer = profiles.session_viewer(&alice_session_1.token).await.unwrap().unwrap();
        assert_eq!((alice_viewer.profile, alice_viewer.admin), (alice.id, true));
        assert_eq!(profiles.session_viewer(&alice_session_2.token).await.unwrap().unwrap().profile, alice.id);
        assert_eq!(profiles.session_viewer(&bob_session.token).await.unwrap().unwrap().profile, bob.id);
        assert_eq!(profiles.viewer(bob.id).await.unwrap().map(|v| (v.profile, v.admin)), Some((bob.id, false)));

        let _ = session_mod::sign_out(State(profiles.clone()), session_headers(&alice_session_1.token))
            .await
            .unwrap();
        assert!(profiles.session_viewer(&alice_session_1.token).await.unwrap().is_none());
        assert_eq!(profiles.session_viewer(&alice_session_2.token).await.unwrap().unwrap().profile, alice.id);

        let (_, axum::Json(switched)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            session_headers(&alice_session_2.token),
            ProfileId(alice.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();
        assert!(profiles.session_viewer(&alice_session_2.token).await.unwrap().is_none());
        assert_eq!(profiles.session_viewer(&switched.token).await.unwrap().unwrap().profile, alice.id);

        let (_, axum::Json(alice_extra)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            HeaderMap::new(),
            ProfileId(alice.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();
        assert!(profiles.session_viewer(&alice_extra.token).await.unwrap().is_some());

        let _ = pin::change(
            State(profiles.clone()),
            Viewer { profile: alice.id, admin: true, region: None },
            ConnectInfo(client),
            session_headers(&switched.token),
            ProfileId(alice.id),
            JsonBody(PinChange {
                current_pin: None,
                pin: Some(pin("1234")),
            }),
        )
        .await
        .unwrap();
        assert!(profiles.session_viewer(&alice_extra.token).await.unwrap().is_none());
        assert_eq!(profiles.session_viewer(&switched.token).await.unwrap().unwrap().profile, alice.id);

        let _ = profile_mod::update(
            State(profiles.clone()),
            Viewer { profile: alice.id, admin: true, region: None },
            ProfileId(bob.id),
            JsonBody(ProfilePatch {
                name: None,
                is_admin: Some(true),
                region: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(profiles.session_viewer(&bob_session.token).await.unwrap().map(|v| v.admin), Some(true));
        assert_eq!(profiles.viewer(bob.id).await.unwrap().map(|v| v.admin), Some(true));

        let _ = profile_mod::update(
            State(profiles.clone()),
            Viewer { profile: alice.id, admin: true, region: None },
            ProfileId(bob.id),
            JsonBody(ProfilePatch {
                name: None,
                is_admin: Some(false),
                region: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(profiles.session_viewer(&bob_session.token).await.unwrap().map(|v| v.admin), Some(false));
        assert_eq!(profiles.viewer(bob.id).await.unwrap().map(|v| v.admin), Some(false));

        let _ = profile_mod::delete(
            State(profiles.clone()),
            Viewer { profile: alice.id, admin: true, region: None },
            ProfileId(bob.id),
            JsonBody(DeleteProfile {
                confirm: "Bob".to_owned(),
            }),
        )
        .await
        .unwrap();
        assert!(profiles.session_viewer(&bob_session.token).await.unwrap().is_none());
        assert!(profiles.viewer(bob.id).await.unwrap().is_none());

        let token_before_restore = switched.token.clone();
        assert!(profiles.session_viewer(&token_before_restore).await.unwrap().is_some());
        context
            .db
            .run(move |conn| session::delete(conn, &token_before_restore))
            .await
            .unwrap();
        assert!(profiles.session_viewer(&switched.token).await.unwrap().is_some());
        profiles.invalidate_all();
        assert!(profiles.session_viewer(&switched.token).await.unwrap().is_none());
    });
}

#[test]
fn concurrent_revoke_and_lookup_never_resurrect_revoked_session() {
    use std::net::SocketAddr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::extract::{ConnectInfo, State};
    use axum::http::HeaderMap;
    use watchit_core::{Context, JsonBody, Viewer};

    use crate::Profiles;
    use crate::pin::{self, PinChange, SignIn};
    use crate::session as session_mod;
    use crate::target::ProfileId;

    let dir = TempDataDir::new("concurrent-revoke");
    let context = Context::open(dir.path()).unwrap();
    let profiles = Profiles::open(&context).unwrap();
    let client: SocketAddr = "127.0.0.1:41001".parse().unwrap();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let alice = context
            .db
            .run(|conn| profile::create(conn, "Alice"))
            .await
            .unwrap();

        for round in 0..20 {
            let (_, axum::Json(session_a)) = session_mod::sign_in(
                State(profiles.clone()),
                ConnectInfo(client),
                HeaderMap::new(),
                ProfileId(alice.id),
                JsonBody(SignIn { pin: None }),
            )
            .await
            .unwrap();
            let (_, axum::Json(session_b)) = session_mod::sign_in(
                State(profiles.clone()),
                ConnectInfo(client),
                HeaderMap::new(),
                ProfileId(alice.id),
                JsonBody(SignIn { pin: None }),
            )
            .await
            .unwrap();

            assert!(profiles.session_viewer(&session_a.token).await.unwrap().is_some());
            assert!(profiles.session_viewer(&session_b.token).await.unwrap().is_some());

            let stop = Arc::new(AtomicBool::new(false));
            let mut readers = Vec::new();
            for _ in 0..4 {
                let profiles = profiles.clone();
                let token = session_a.token.clone();
                let stop = Arc::clone(&stop);
                readers.push(tokio::spawn(async move {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = profiles.session_viewer(&token).await.unwrap();
                    }
                }));
            }

            if round % 2 == 0 {
                let _ = session_mod::sign_out(State(profiles.clone()), session_headers(&session_a.token))
                    .await
                    .unwrap();
            } else {
                let _ = pin::change(
                    State(profiles.clone()),
                    Viewer { profile: alice.id, admin: true, region: None },
                    ConnectInfo(client),
                    session_headers(&session_b.token),
                    ProfileId(alice.id),
                    JsonBody(PinChange {
                        current_pin: None,
                        pin: None,
                    }),
                )
                .await
                .unwrap();
            }

            stop.store(true, Ordering::Relaxed);
            for reader in readers {
                reader.await.unwrap();
            }

            assert!(
                profiles.session_viewer(&session_a.token).await.unwrap().is_none(),
                "stale session served after round {round}"
            );
        }
    });
}

#[test]
fn cancelled_async_mutation_keeps_guard_active_until_db_commit() {
    use std::net::SocketAddr;
    use std::sync::mpsc;
    use std::time::Duration;

    use axum::extract::{ConnectInfo, State};
    use axum::http::HeaderMap;
    use watchit_core::{Context, JsonBody};

    use crate::Profiles;
    use crate::pin::SignIn;
    use crate::session as session_mod;
    use crate::target::ProfileId;

    let dir = TempDataDir::new("cancel-guard");
    let context = Context::open(dir.path()).unwrap();
    let profiles = Profiles::open(&context).unwrap();
    let client: SocketAddr = "127.0.0.1:41002".parse().unwrap();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let alice = context
            .db
            .run(|conn| profile::create(conn, "Alice"))
            .await
            .unwrap();
        let (_, axum::Json(session_a)) = session_mod::sign_in(
            State(profiles.clone()),
            ConnectInfo(client),
            HeaderMap::new(),
            ProfileId(alice.id),
            JsonBody(SignIn { pin: None }),
        )
        .await
        .unwrap();

        assert!(profiles.session_viewer(&session_a.token).await.unwrap().is_some());

        let (locked_tx, locked_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let db_path = context.paths.database();
        let locker = std::thread::spawn(move || {
            let conn = Connection::open(db_path).unwrap();
            conn.execute_batch("PRAGMA busy_timeout = 5000; BEGIN IMMEDIATE;").unwrap();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            conn.execute_batch("COMMIT;").unwrap();
        });
        locked_rx.recv().unwrap();

        let sign_out_profiles = profiles.clone();
        let sign_out_token = session_a.token.clone();
        let sign_out_task = tokio::spawn(async move {
            let _ = session_mod::sign_out(State(sign_out_profiles), session_headers(&sign_out_token)).await;
        });

        std::thread::sleep(Duration::from_millis(30));
        sign_out_task.abort();
        let _ = sign_out_task.await;

        let _ = profiles.session_viewer(&session_a.token).await.unwrap();

        release_tx.send(()).unwrap();
        locker.join().unwrap();

        let mut cleared = false;
        for _ in 0..100 {
            if profiles.session_viewer(&session_a.token).await.unwrap().is_none() {
                cleared = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cleared, "cancelled sign_out left stale session cached after commit");
    });
}

#[test]
fn concurrent_bootstrap_profile_creation_allows_only_one_unauthenticated_admin() {
    use std::sync::Arc;

    use axum::extract::State;
    use tokio::sync::Barrier;
    use watchit_core::{Context, JsonBody};

    use crate::Profiles;
    use crate::profile::{self as profile_mod, NewProfile};

    let dir = TempDataDir::new("bootstrap-race");
    let context = Context::open(dir.path()).unwrap();
    let profiles = Profiles::open(&context).unwrap();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let count = 8;
        let barrier = Arc::new(Barrier::new(count));
        let mut tasks = Vec::with_capacity(count);
        for index in 0..count {
            let profiles = profiles.clone();
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                profile_mod::create(
                    State(profiles),
                    None,
                    JsonBody(NewProfile {
                        name: format!("User{index}"),
                    }),
                )
                .await
            }));
        }

        let mut created = 0usize;
        let mut unauthorized = 0usize;
        for task in tasks {
            match task.await.unwrap() {
                Ok((status, axum::Json(profile))) => {
                    assert_eq!(status, StatusCode::CREATED);
                    assert!(profile.is_admin);
                    created += 1;
                }
                Err(error) => {
                    assert_eq!(error.status, StatusCode::UNAUTHORIZED);
                    unauthorized += 1;
                }
            }
        }
        assert_eq!(created, 1);
        assert_eq!(unauthorized, count - 1);

        let all = context.db.run(|conn| profile::list(conn)).await.unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].is_admin);
    });
}
