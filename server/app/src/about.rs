use axum::routing::get;
use axum::{Json, Router};
use ts_rs::TS;

#[derive(serde::Serialize, TS)]
#[ts(export_to = "about/")]
pub struct About {
    version: &'static str,
    git_sha: &'static str,
}

fn metadata(value: Option<&'static str>, fallback: &'static str) -> &'static str {
    value.map(str::trim).filter(|value| !value.is_empty()).unwrap_or(fallback)
}

pub fn version() -> &'static str {
    metadata(option_env!("WATCHIT_BUILD_VERSION"), env!("CARGO_PKG_VERSION"))
}

pub fn git_sha() -> &'static str {
    metadata(option_env!("WATCHIT_GIT_SHA"), "dev")
}

fn nightly_parts(version: &str) -> Option<(semver::Version, u64, &str)> {
    let (base, suffix) = version.split_once("-nightly.")?;
    let (timestamp, revision) = suffix.split_once('.')?;
    let sha = revision.strip_prefix('g').unwrap_or(revision);
    if timestamp.len() != 12 || !timestamp.bytes().all(|c| c.is_ascii_digit()) || sha.is_empty() || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let base = semver::Version::parse(base).ok()?;
    if !base.pre.is_empty() || !base.build.is_empty() {
        return None;
    }
    Some((base, timestamp.parse().ok()?, sha))
}

pub fn embeds_revision(version: &str, sha: &str) -> bool {
    nightly_parts(version).is_some_and(|(_, _, short)| short.starts_with(sha) || sha.starts_with(short))
}

fn strip_version_prefix(version: &str) -> &str {
    let trimmed = version.trim();
    trimmed.strip_prefix('v').unwrap_or(trimmed)
}

pub fn is_newer_stable(current: &str, remote: &str) -> bool {
    let base = current.split_once("-nightly.").map_or(current, |(base, _)| base);
    let Ok(current_ver) = semver::Version::parse(strip_version_prefix(base)) else {
        return false;
    };
    let Ok(remote_ver) = semver::Version::parse(strip_version_prefix(remote)) else {
        return false;
    };
    remote_ver > current_ver
}

pub fn is_newer_nightly(current: &str, remote: &str) -> bool {
    let Some((base, timestamp, revision)) = nightly_parts(remote) else {
        return false;
    };
    let Some((installed, built, _)) = nightly_parts(current) else {
        return semver::Version::parse(current).is_ok_and(|stable| stable.pre.is_empty() && base >= stable);
    };
    match (base, timestamp).cmp(&(installed, built)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => !embeds_revision(current, revision),
    }
}

async fn show() -> Json<About> {
    Json(About {
        version: version(),
        git_sha: git_sha(),
    })
}

pub fn router() -> Router {
    Router::new().route("/api/about", get(show))
}

pub fn export_types(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    About::export_all(config)
}
