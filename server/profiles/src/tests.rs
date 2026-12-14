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
