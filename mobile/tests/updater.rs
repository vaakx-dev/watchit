use watchit_mobile_lib::updater::{
    Channel, ManifestAsset, ReleaseManifest, UpdateProgress, asset_download_url,
    build_update_info, compute_progress, is_newer_stable, manifest_url, select_apk_asset,
    validate_download_url, verify_sha256,
};

const VALID_SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn builds_static_manifest_and_deterministic_asset_urls() {
    assert_eq!(
        manifest_url(Channel::Stable),
        "https://github.com/vaakx-dev/watchit/releases/latest/download/release.json"
    );
    assert_eq!(
        manifest_url(Channel::Nightly),
        "https://github.com/vaakx-dev/watchit/releases/download/nightly/release.json"
    );
    assert_eq!(
        asset_download_url("v0.5.0", "watchit-android.apk"),
        "https://github.com/vaakx-dev/watchit/releases/download/v0.5.0/watchit-android.apk"
    );
}

#[test]
fn validates_github_https_download_urls_only() {
    assert!(
        validate_download_url(
            "https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit-android.apk"
        )
        .is_ok()
    );
    assert!(
        validate_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/watchit.apk"
        )
        .is_ok()
    );
    assert!(
        validate_download_url(
            "http://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit-android.apk"
        )
        .is_err()
    );
    assert!(validate_download_url("https://evil.example.com/watchit-android.apk").is_err());
    assert!(validate_download_url("file:///tmp/watchit.apk").is_err());
}

#[test]
fn verifies_sha256_digests_strictly() {
    assert!(verify_sha256(VALID_SHA, VALID_SHA).is_ok());
    assert!(verify_sha256(VALID_SHA, &VALID_SHA.to_uppercase()).is_ok());
    assert!(
        verify_sha256(
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            VALID_SHA
        )
        .is_err()
    );
    assert!(verify_sha256(VALID_SHA, "not-a-sha256").is_err());
    assert!(verify_sha256(VALID_SHA, "").is_err());
}

#[test]
fn compares_stable_semver_versions() {
    assert!(is_newer_stable("0.1.6", "v0.2.0"));
    assert!(is_newer_stable("0.1.6", "0.1.7"));
    assert!(!is_newer_stable("0.1.6", "v0.1.6"));
    assert!(!is_newer_stable("0.2.0", "v0.1.9"));
    assert!(!is_newer_stable("0.1.6", "nightly"));
}

#[test]
fn selects_expected_apk_asset_per_channel() {
    let assets = vec![
        ManifestAsset {
            name: "watchit_0.2.0_x64-setup.exe".into(),
            sha256: VALID_SHA.into(),
        },
        ManifestAsset {
            name: "watchit-android-nightly.apk".into(),
            sha256: VALID_SHA.into(),
        },
        ManifestAsset {
            name: "watchit-android.apk".into(),
            sha256: VALID_SHA.into(),
        },
    ];

    assert_eq!(
        select_apk_asset(&assets, Channel::Stable).unwrap().name,
        "watchit-android.apk"
    );
    assert_eq!(
        select_apk_asset(&assets, Channel::Nightly).unwrap().name,
        "watchit-android-nightly.apk"
    );
}

#[test]
fn builds_stable_and_nightly_update_info() {
    let stable_manifest = ReleaseManifest {
        tag: "v0.2.0".into(),
        version: "0.2.0".into(),
        published_at: "2026-12-07T00:00:00Z".into(),
        notes: "Android release".into(),
        assets: vec![ManifestAsset {
            name: "watchit-android.apk".into(),
            sha256: VALID_SHA.into(),
        }],
    };
    let stable_info = build_update_info(&stable_manifest, Channel::Stable, "0.1.6").unwrap();
    assert!(stable_info.available);
    assert_eq!(stable_info.channel, "stable");
    assert_eq!(stable_info.latest_version, "0.2.0");
    assert_eq!(stable_info.asset_name, "watchit-android.apk");
    assert_eq!(
        stable_info.download_url,
        "https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit-android.apk"
    );
    assert_eq!(stable_info.sha256, VALID_SHA);

    let nightly_manifest = ReleaseManifest {
        tag: "nightly".into(),
        version: "0.4.0-nightly.202612070300.abc1234".into(),
        published_at: "2026-12-07T03:00:00Z".into(),
        notes: "Nightly build".into(),
        assets: vec![ManifestAsset {
            name: "watchit-android-nightly.apk".into(),
            sha256: VALID_SHA.into(),
        }],
    };
    let fresh_nightly = build_update_info(&nightly_manifest, Channel::Nightly, "0.1.6").unwrap();
    assert!(fresh_nightly.available);

    let running = &nightly_manifest.version;
    let installed = build_update_info(&nightly_manifest, Channel::Nightly, running).unwrap();
    assert!(!installed.available);
    assert_eq!(&installed.current_version, running);
    let older = "0.4.0-nightly.202612070100.def5678";
    assert!(build_update_info(&nightly_manifest, Channel::Nightly, older).unwrap().available);
    for current in ["0.4.1", "0.4.0-nightly.202612070301.g0123456", "0.4.0-nightly.202612070300.gabc1234"] {
        assert!(!build_update_info(&nightly_manifest, Channel::Nightly, current).unwrap().available);
    }
    for current in ["0.4.0", "0.4.0-nightly.202612070300.g0123456", "0.3.9-nightly.202612080300.abc1234"] {
        assert!(build_update_info(&nightly_manifest, Channel::Nightly, current).unwrap().available);
    }
    assert!(!is_newer_stable(running, "v0.4.0"));
    assert!(is_newer_stable(running, "v0.4.1"));
}

#[test]
fn computes_update_download_progress_safely() {
    assert_eq!(
        compute_progress(500, Some(1000)),
        UpdateProgress {
            downloaded: 500,
            total: Some(1000),
            percent: Some(50),
        }
    );
    assert_eq!(
        compute_progress(1500, Some(1000)),
        UpdateProgress {
            downloaded: 1500,
            total: Some(1000),
            percent: Some(100),
        }
    );
    assert_eq!(
        compute_progress(250, Some(0)),
        UpdateProgress {
            downloaded: 250,
            total: Some(0),
            percent: None,
        }
    );
    assert_eq!(
        compute_progress(250, None),
        UpdateProgress {
            downloaded: 250,
            total: None,
            percent: None,
        }
    );
}
