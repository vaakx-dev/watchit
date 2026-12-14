use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use reqwest::Url;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

use crate::segments::{TitleKey, parse_title_id};
use crate::webvtt;

const OPENSUBTITLES_BASE: &str = "https://opensubtitles-v3.strem.io/subtitles";
const LIST_TIMEOUT: Duration = Duration::from_secs(3);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const LIST_CACHE_CAPACITY: usize = 256;
const VTT_CACHE_CAPACITY: usize = 64;
const HIT_TTL: Duration = Duration::from_secs(30 * 60);
const MISS_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_SUBTITLE_BYTES: usize = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;

const ALLOWED_HOST_SUFFIXES: [&str; 3] = ["strem.io", "opensubtitles.org", "opensubtitles.com"];

const LANGUAGE_LABELS: [(&str, &str); 28] = [
    ("eng", "English"),
    ("spa", "Spanish"),
    ("fre", "French"),
    ("fra", "French"),
    ("ger", "German"),
    ("deu", "German"),
    ("ita", "Italian"),
    ("por", "Portuguese"),
    ("pob", "Portuguese (Brazil)"),
    ("rus", "Russian"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
    ("chi", "Chinese"),
    ("zho", "Chinese"),
    ("ara", "Arabic"),
    ("dut", "Dutch"),
    ("nld", "Dutch"),
    ("pol", "Polish"),
    ("swe", "Swedish"),
    ("tur", "Turkish"),
    ("hin", "Hindi"),
    ("dan", "Danish"),
    ("fin", "Finnish"),
    ("cze", "Czech"),
    ("ces", "Czech"),
    ("gre", "Greek"),
    ("ell", "Greek"),
    ("ukr", "Ukrainian"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "playback/")]
pub struct RemoteSubtitle {
    pub id: String,
    pub lang: String,
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "playback/")]
pub struct RemoteSubtitlesResponse {
    pub subtitles: Vec<RemoteSubtitle>,
}

struct Cached<T> {
    value: T,
    expires_at: Instant,
}

pub struct OpenSubtitles {
    http: reqwest::Client,
    list_cache: Mutex<HashMap<String, Cached<Vec<RemoteSubtitle>>>>,
    vtt_cache: Mutex<HashMap<String, Cached<String>>>,
}

impl OpenSubtitles {
    pub fn new() -> Self {
        let policy = Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("Too many redirects.");
            }
            if is_allowed_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Redirect target is not an allowed subtitle host.")
            }
        });
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(policy)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            list_cache: Mutex::new(HashMap::new()),
            vtt_cache: Mutex::new(HashMap::new()),
        }
    }

    pub async fn list(&self, title_id: &str) -> AppResult<RemoteSubtitlesResponse> {
        let key = parse_title_id(title_id).ok_or_else(|| AppError::bad_request("Invalid title id."))?;
        if let Some(subtitles) = read_cache(&self.list_cache, title_id) {
            return Ok(RemoteSubtitlesResponse { subtitles });
        }
        let endpoint = match &key {
            TitleKey::Movie { imdb_id } => format!("{OPENSUBTITLES_BASE}/movie/{imdb_id}.json"),
            TitleKey::Episode { imdb_id, season, episode } => {
                format!("{OPENSUBTITLES_BASE}/series/{imdb_id}:{season}:{episode}.json")
            }
        };
        let subtitles = fetch_list(&self.http, &endpoint).await;
        let ttl = if subtitles.is_empty() { MISS_TTL } else { HIT_TTL };
        write_cache(&self.list_cache, LIST_CACHE_CAPACITY, title_id, subtitles.clone(), ttl);
        Ok(RemoteSubtitlesResponse { subtitles })
    }

    pub async fn fetch_webvtt(&self, raw_url: &str) -> AppResult<String> {
        let url = validate_subtitle_url(raw_url)?;
        let cache_key = url.as_str().to_owned();
        if let Some(vtt) = read_cache(&self.vtt_cache, &cache_key) {
            return Ok(vtt);
        }
        let response = self
            .http
            .get(url.clone())
            .timeout(FETCH_TIMEOUT)
            .send()
            .await
            .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "Could not fetch subtitle."))?;
        if !response.status().is_success() {
            return Err(AppError::new(StatusCode::BAD_GATEWAY, "Subtitle server returned an error."));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SUBTITLE_BYTES as u64)
        {
            return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "Could not read subtitle body."))?;
        if bytes.len() > MAX_SUBTITLE_BYTES {
            return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
        }
        let vtt = convert_bytes(&bytes, url.path());
        write_cache(&self.vtt_cache, VTT_CACHE_CAPACITY, &cache_key, vtt.clone(), HIT_TTL);
        Ok(vtt)
    }
}

pub fn validate_subtitle_url(raw: &str) -> AppResult<Url> {
    let url = Url::parse(raw.trim()).map_err(|_| AppError::bad_request("Invalid subtitle URL."))?;
    if !is_allowed_url(&url) {
        return Err(AppError::bad_request("Subtitle URL host is not allowed."));
    }
    Ok(url)
}

fn is_allowed_url(url: &Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if !matches!(url.port(), None | Some(443)) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    let host = host.to_ascii_lowercase();
    ALLOWED_HOST_SUFFIXES
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

#[derive(Deserialize)]
struct StremioResponse {
    #[serde(default)]
    subtitles: Vec<StremioSubtitle>,
}

#[derive(Deserialize)]
struct StremioSubtitle {
    id: Option<String>,
    url: Option<String>,
    lang: Option<String>,
}

async fn fetch_list(http: &reqwest::Client, endpoint: &str) -> Vec<RemoteSubtitle> {
    let Ok(response) = http.get(endpoint).timeout(LIST_TIMEOUT).send().await else {
        return Vec::new();
    };
    if !response.status().is_success() {
        return Vec::new();
    }
    let Ok(body) = response.bytes().await else {
        return Vec::new();
    };
    parse_stremio_list(&body)
}

fn parse_stremio_list(bytes: &[u8]) -> Vec<RemoteSubtitle> {
    let Ok(parsed) = serde_json::from_slice::<StremioResponse>(bytes) else {
        return Vec::new();
    };
    let mut seen_urls = std::collections::HashSet::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut results = Vec::new();
    for (index, item) in parsed.subtitles.into_iter().enumerate() {
        let Some(raw_url) = item.url else { continue };
        let Ok(url) = validate_subtitle_url(&raw_url) else { continue };
        let url_str = url.as_str().to_owned();
        if !seen_urls.insert(url_str.clone()) {
            continue;
        }
        let lang = item
            .lang
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("und")
            .to_ascii_lowercase();
        let count = counts.entry(lang.clone()).or_insert(0);
        *count += 1;
        let base_label = language_label(&lang);
        let label = if *count == 1 {
            base_label
        } else {
            format!("{base_label} ({count})")
        };
        let id = item
            .id
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("ext-{index}"));
        results.push(RemoteSubtitle {
            id,
            lang,
            label,
            url: url_str,
        });
    }
    results
}

fn language_label(code: &str) -> String {
    LANGUAGE_LABELS
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| code.to_ascii_uppercase())
}

fn convert_bytes(bytes: &[u8], path: &str) -> String {
    let lower_path = path.to_ascii_lowercase();
    if lower_path.ends_with(".vtt") {
        return webvtt::normalize_webvtt(bytes);
    }
    let decoded = webvtt::decode_text(bytes);
    if decoded.trim_start().starts_with("WEBVTT") {
        return webvtt::normalize_webvtt(bytes);
    }
    webvtt::srt_to_webvtt(bytes)
}

fn read_cache<T: Clone>(mutex: &Mutex<HashMap<String, Cached<T>>>, key: &str) -> Option<T> {
    let now = Instant::now();
    let mut cache = lock(mutex);
    let entry = cache.get(key)?;
    if entry.expires_at > now {
        return Some(entry.value.clone());
    }
    cache.remove(key);
    None
}

fn write_cache<T>(mutex: &Mutex<HashMap<String, Cached<T>>>, capacity: usize, key: &str, value: T, ttl: Duration) {
    let now = Instant::now();
    let mut cache = lock(mutex);
    cache.retain(|_, entry| entry.expires_at > now);
    while cache.len() >= capacity {
        let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, entry)| entry.expires_at)
            .map(|(entry_key, _)| entry_key.clone())
        else {
            break;
        };
        cache.remove(&oldest);
    }
    cache.insert(
        key.to_owned(),
        Cached {
            value,
            expires_at: now + ttl,
        },
    );
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_allowed_subtitle_hosts_and_blocks_ssrf_targets() {
        assert!(validate_subtitle_url("https://opensubtitles-v3.strem.io/subtitles/movie/tt0133093.json").is_ok());
        assert!(validate_subtitle_url("https://subs5.strem.io/en/download/subencoding-utf8/file/123.srt").is_ok());
        assert!(validate_subtitle_url("https://dl.opensubtitles.org/en/download/file/123").is_ok());
        assert!(validate_subtitle_url("https://api.opensubtitles.com/download/123").is_ok());

        let rejected = [
            "http://subs5.strem.io/file.srt",
            "https://127.0.0.1/secret",
            "https://169.254.169.254/latest/meta-data/",
            "https://[::1]/secret",
            "https://localhost/file.srt",
            "https://user:pass@subs5.strem.io/file.srt",
            "https://subs5.strem.io:8443/file.srt",
            "https://evil-strem.io/file.srt",
            "https://strem.io.evil.com/file.srt",
            "file:///C:/Windows/win.ini",
        ];
        for raw in rejected {
            assert!(validate_subtitle_url(raw).is_err(), "expected rejection for {raw}");
        }
    }

    #[test]
    fn parses_stremio_subtitles_and_drops_disallowed_urls() {
        let json = br#"{
            "subtitles": [
                { "id": "1", "lang": "eng", "url": "https://subs5.strem.io/1.srt" },
                { "id": "2", "lang": "eng", "url": "https://subs5.strem.io/2.srt" },
                { "id": "3", "lang": "spa", "url": "https://dl.opensubtitles.org/3.srt" },
                { "id": "bad", "lang": "eng", "url": "http://127.0.0.1:8080/internal" }
            ]
        }"#;
        let list = parse_stremio_list(json);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].label, "English");
        assert_eq!(list[1].label, "English (2)");
        assert_eq!(list[2].label, "Spanish");
    }

    #[test]
    fn converts_fetched_srt_and_vtt_bytes_through_webvtt() {
        let srt = b"1\r\n00:00:01,200 --> 00:00:03,400\r\nCaf\xE9\r\n";
        let vtt = convert_bytes(srt, "/download/file.srt");
        assert_eq!(vtt, "WEBVTT\n\n1\n00:00:01.200 --> 00:00:03.400\nCaf\u{00E9}\n");

        let raw_vtt = b"WEBVTT\r\n\r\n00:00:01.000 --> 00:00:02.000\r\nHi";
        assert_eq!(
            convert_bytes(raw_vtt, "/download/file.vtt"),
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n"
        );
    }
}
