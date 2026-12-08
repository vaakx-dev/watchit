use watchit_mobile_lib::updater::{
    Channel, GithubRelease, NightlyRecord, ReleaseAsset, UpdateProgress, build_update_info,
    compute_progress, is_newer_stable, select_apk_asset, validate_download_url,
};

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
        ReleaseAsset {
            name: "watchit_0.2.0_x64-setup.exe".into(),
            browser_download_url: "https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/setup.exe".into(),
        },
        ReleaseAsset {
            name: "watchit-android-nightly.apk".into(),
            browser_download_url: "https://github.com/vaakx-dev/watchit/releases/download/nightly/watchit-android-nightly.apk".into(),
        },
        ReleaseAsset {
            name: "watchit-android.apk".into(),
            browser_download_url: "https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit-android.apk".into(),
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
    let stable_release = GithubRelease {
        tag_name: "v0.2.0".into(),
        body: "Android release".into(),
        published_at: "2026-12-07T00:00:00Z".into(),
        prerelease: false,
        assets: vec![ReleaseAsset {
            name: "watchit-android.apk".into(),
            browser_download_url: "https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit-android.apk".into(),
        }],
    };
    let stable_info = build_update_info(&stable_release, Channel::Stable, "0.1.6", None).unwrap();
    assert!(stable_info.available);
    assert_eq!(stable_info.channel, "stable");
    assert_eq!(stable_info.latest_version, "0.2.0");
    assert_eq!(stable_info.asset_name, "watchit-android.apk");

    let nightly_release = GithubRelease {
        tag_name: "nightly".into(),
        body: "Nightly build".into(),
        published_at: "2026-12-07T03:00:00Z".into(),
        prerelease: true,
        assets: vec![ReleaseAsset {
            name: "watchit-android-nightly.apk".into(),
            browser_download_url: "https://github.com/vaakx-dev/watchit/releases/download/nightly/watchit-android-nightly.apk".into(),
        }],
    };
    let fresh_nightly = build_update_info(&nightly_release, Channel::Nightly, "0.1.6", None).unwrap();
    assert!(fresh_nightly.available);

    let same_record = NightlyRecord {
        tag: "nightly".into(),
        published_at: "2026-12-07T03:00:00Z".into(),
    };
    let installed_nightly =
        build_update_info(&nightly_release, Channel::Nightly, "0.1.6", Some(&same_record)).unwrap();
    assert!(!installed_nightly.available);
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
