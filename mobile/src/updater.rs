use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

const REPO: &str = "vaakx-dev/watchit";
const USER_AGENT: &str = "watchit-mobile";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const UPDATES_DIR: &str = "updates";
const APK_FILE: &str = "watchit-update.apk";
const NIGHTLY_STATE_FILE: &str = "nightly-release.json";
const STABLE_ASSET: &str = "watchit-android.apk";
const NIGHTLY_ASSET: &str = "watchit-android-nightly.apk";
const PROGRESS_EVENT: &str = "android-update-progress";
const PROGRESS_INTERVAL_MS: u64 = 120;

static DOWNLOAD_CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<u8>,
}

pub fn compute_progress(downloaded: u64, total: Option<u64>) -> UpdateProgress {
    let percent = total
        .filter(|size| *size > 0)
        .map(|size| ((downloaded.saturating_mul(100)) / size).min(100) as u8);
    UpdateProgress {
        downloaded,
        total,
        percent,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
}

impl Channel {
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw.map(str::trim) {
            None | Some("") | Some("stable") => Ok(Self::Stable),
            Some("nightly") => Ok(Self::Nightly),
            Some(other) => Err(format!("Unsupported update channel: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub available: bool,
    pub channel: String,
    pub current_version: String,
    pub latest_version: String,
    pub tag: String,
    pub release_notes: String,
    pub download_url: String,
    pub asset_name: String,
    pub published_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NightlyRecord {
    pub tag: String,
    pub published_at: String,
}

pub fn validate_download_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "Invalid download URL".to_string())?;
    if url.scheme() != "https" {
        return Err("Update download URL must use https://".into());
    }
    let Some(host) = url.host_str() else {
        return Err("Update download URL must include a host".into());
    };
    if !is_allowed_download_host(host) {
        return Err(format!("Disallowed update host: {host}"));
    }
    Ok(url)
}

fn is_allowed_download_host(host: &str) -> bool {
    matches!(host, "github.com" | "objects.githubusercontent.com")
}

fn is_allowed_redirect_host(host: &str) -> bool {
    is_allowed_download_host(host) || host == "release-assets.githubusercontent.com"
}

pub fn strip_version_prefix(tag: &str) -> &str {
    tag.trim().strip_prefix('v').unwrap_or(tag.trim())
}

pub fn is_newer_stable(current: &str, latest_tag: &str) -> bool {
    let Ok(current_ver) = Version::parse(strip_version_prefix(current)) else {
        return false;
    };
    let Ok(latest_ver) = Version::parse(strip_version_prefix(latest_tag)) else {
        return false;
    };
    latest_ver > current_ver
}

pub fn select_apk_asset(assets: &[ReleaseAsset], channel: Channel) -> Option<&ReleaseAsset> {
    let preferred = match channel {
        Channel::Stable => STABLE_ASSET,
        Channel::Nightly => NIGHTLY_ASSET,
    };
    if let Some(exact) = assets.iter().find(|asset| asset.name == preferred) {
        return Some(exact);
    }
    let apks: Vec<&ReleaseAsset> = assets
        .iter()
        .filter(|asset| asset.name.ends_with(".apk"))
        .collect();
    match channel {
        Channel::Nightly => apks
            .iter()
            .copied()
            .find(|asset| asset.name.contains("nightly"))
            .or_else(|| apks.first().copied()),
        Channel::Stable => apks
            .iter()
            .copied()
            .find(|asset| !asset.name.contains("nightly"))
            .or_else(|| apks.first().copied()),
    }
}

pub fn build_update_info(
    release: &GithubRelease,
    channel: Channel,
    current_version: &str,
    last_nightly: Option<&NightlyRecord>,
) -> Result<UpdateInfo, String> {
    let asset = select_apk_asset(&release.assets, channel)
        .ok_or_else(|| "No Android APK asset found in release".to_string())?;
    let download_url = validate_download_url(&asset.browser_download_url)?;
    let latest_version = strip_version_prefix(&release.tag_name).to_string();
    let available = match channel {
        Channel::Stable => is_newer_stable(current_version, &release.tag_name),
        Channel::Nightly => match last_nightly {
            Some(record) => {
                record.tag != release.tag_name || record.published_at != release.published_at
            }
            None => true,
        },
    };
    Ok(UpdateInfo {
        available,
        channel: channel.as_str().to_string(),
        current_version: current_version.to_string(),
        latest_version,
        tag: release.tag_name.clone(),
        release_notes: release.body.clone(),
        download_url: download_url.to_string(),
        asset_name: asset.name.clone(),
        published_at: release.published_at.clone(),
    })
}

fn api_client() -> Result<Client, String> {
    let redirect = Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects");
        }
        let valid = attempt.url().scheme() == "https"
            && attempt
                .url()
                .host_str()
                .is_some_and(is_allowed_redirect_host);
        if valid {
            attempt.follow()
        } else {
            attempt.error("Disallowed redirect host")
        }
    });
    Client::builder()
        .user_agent(USER_AGENT)
        .redirect(redirect)
        .build()
        .map_err(|err| err.to_string())
}

async fn fetch_release(client: &Client, channel: Channel) -> Result<GithubRelease, String> {
    match channel {
        Channel::Stable => {
            let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
            fetch_json(client, &url).await
        }
        Channel::Nightly => {
            let tag_url = format!("https://api.github.com/repos/{REPO}/releases/tags/nightly");
            if let Ok(release) = fetch_json::<GithubRelease>(client, &tag_url).await {
                return Ok(release);
            }
            let list_url = format!("https://api.github.com/repos/{REPO}/releases?per_page=20");
            let releases: Vec<GithubRelease> = fetch_json(client, &list_url).await?;
            releases
                .into_iter()
                .find(|release| release.prerelease && release.tag_name.contains("nightly"))
                .ok_or_else(|| "No nightly release found".to_string())
        }
    }
}

async fn fetch_json<T: for<'de> Deserialize<'de>>(client: &Client, url: &str) -> Result<T, String> {
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub API returned {}", response.status()));
    }
    response.json::<T>().await.map_err(|err| err.to_string())
}

fn load_nightly_record(dir: &Path) -> Option<NightlyRecord> {
    let raw = fs::read_to_string(dir.join(NIGHTLY_STATE_FILE)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_nightly_record(dir: &Path, record: &NightlyRecord) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let payload = serde_json::to_string_pretty(record).map_err(|err| err.to_string())?;
    fs::write(dir.join(NIGHTLY_STATE_FILE), payload).map_err(|err| err.to_string())
}

fn cached_apk_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(UPDATES_DIR).join(APK_FILE)
}

async fn download_apk(
    app: &AppHandle,
    client: &Client,
    url: &Url,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    DOWNLOAD_CANCELLED.store(false, Ordering::SeqCst);
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        return Err(format!("APK download failed with {}", response.status()));
    }
    let total = response.content_length();
    let updates_dir = cache_dir.join(UPDATES_DIR);
    fs::create_dir_all(&updates_dir).map_err(|err| err.to_string())?;
    let target = cached_apk_path(cache_dir);
    let temp = updates_dir.join("watchit-update.tmp");
    let mut file = File::create(&temp).map_err(|err| err.to_string())?;
    let mut stream = response.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_millis(PROGRESS_INTERVAL_MS);
    let _ = app.emit(PROGRESS_EVENT, compute_progress(0, total));

    while let Some(chunk) = stream.next().await {
        if DOWNLOAD_CANCELLED.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(&temp);
            return Err("Update download cancelled".into());
        }
        let bytes = match chunk {
            Ok(data) => data,
            Err(err) => {
                drop(file);
                let _ = fs::remove_file(&temp);
                return Err(err.to_string());
            }
        };
        if let Err(err) = file.write_all(&bytes) {
            drop(file);
            let _ = fs::remove_file(&temp);
            return Err(err.to_string());
        }
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        if last_emit.elapsed() >= Duration::from_millis(PROGRESS_INTERVAL_MS) {
            last_emit = Instant::now();
            let _ = app.emit(PROGRESS_EVENT, compute_progress(downloaded, total));
        }
    }

    file.flush().map_err(|err| err.to_string())?;
    drop(file);
    fs::rename(&temp, &target).map_err(|err| err.to_string())?;
    let _ = app.emit(PROGRESS_EVENT, compute_progress(downloaded, total.or(Some(downloaded))));
    Ok(target)
}

#[cfg(target_os = "android")]
fn launch_installer(apk_path: &Path) -> Result<(), String> {
    use jni::objects::{JString, JValue};

    use crate::android::{load_class, with_env};

    let path_str = apk_path
        .to_str()
        .ok_or_else(|| "Invalid APK path encoding".to_string())?;
    let error = with_env(|env, context| {
        let installer_class = load_class(env, context, "app.watchit.mobile.UpdateInstaller")?;
        let path_arg = env.new_string(path_str).map_err(|err| err.to_string())?;
        let result = env
            .call_static_method(
                installer_class,
                "install",
                "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(context), JValue::Object(&path_arg)],
            )
            .map_err(|err| err.to_string())?
            .l()
            .map_err(|err| err.to_string())?;
        if result.is_null() {
            return Ok(String::new());
        }
        let jstr = JString::from(result);
        let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
        Ok(String::from(value))
    })?;
    if !error.trim().is_empty() {
        return Err(error);
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn launch_installer(_apk_path: &Path) -> Result<(), String> {
    Err("Android update installer is only supported on Android".into())
}

#[tauri::command]
pub async fn check_android_update(
    app: AppHandle,
    channel: Option<String>,
) -> Result<UpdateInfo, String> {
    let parsed_channel = Channel::parse(channel.as_deref())?;
    let client = api_client()?;
    let release = fetch_release(&client, parsed_channel).await?;
    let last_nightly = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|dir| load_nightly_record(&dir));
    build_update_info(&release, parsed_channel, CURRENT_VERSION, last_nightly.as_ref())
}

#[tauri::command]
pub async fn download_android_update(app: AppHandle, url: String) -> Result<String, String> {
    let valid_url = validate_download_url(&url)?;
    let client = api_client()?;
    let cache_dir = app.path().app_cache_dir().map_err(|err| err.to_string())?;
    let apk_path = download_apk(&app, &client, &valid_url, &cache_dir).await?;
    if valid_url.as_str().contains("nightly") {
        if let Ok(release) = fetch_release(&client, Channel::Nightly).await {
            if let Ok(data_dir) = app.path().app_data_dir() {
                let record = NightlyRecord {
                    tag: release.tag_name,
                    published_at: release.published_at,
                };
                let _ = save_nightly_record(&data_dir, &record);
            }
        }
    }
    Ok(apk_path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn cancel_android_update_download() -> Result<(), String> {
    DOWNLOAD_CANCELLED.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub fn launch_android_update(app: AppHandle) -> Result<(), String> {
    let cache_dir = app.path().app_cache_dir().map_err(|err| err.to_string())?;
    let apk_path = cached_apk_path(&cache_dir);
    if !apk_path.is_file() {
        return Err("Update package is missing. Download the update again.".into());
    }
    launch_installer(&apk_path)
}

#[tauri::command]
pub async fn install_android_update(app: AppHandle, url: String) -> Result<(), String> {
    let _ = download_android_update(app.clone(), url).await?;
    launch_android_update(app)
}
