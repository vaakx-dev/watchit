use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Deserialize;
use tokio::sync::OnceCell;
use watchit_core::{AppError, AppResult};

use super::describe::SourceHealth;
use super::languages;
use super::result::{Candidate, TorrentResult, Traits};
use crate::release::{Hdr, Resolution, audio, episode, video};
use crate::title_id::TitleId;
use crate::transfers::valid_info_hash;

const ADDON: &str = "https://torrentio.strem.fun";
const TIMEOUT: Duration = Duration::from_secs(10);
const CACHE_TTL: Duration = Duration::from_secs(300);
const STALE_TTL: Duration = Duration::from_secs(1800);
const CACHE_MAX_ENTRIES: usize = 256;

#[derive(Clone)]
struct CacheEntry {
    inserted_at: Instant,
    candidates: Vec<Candidate>,
}

type InFlight = Arc<OnceCell<Vec<Candidate>>>;

#[derive(Clone)]
pub struct Cache {
    ttl: Duration,
    stale_ttl: Duration,
    max_entries: usize,
    entries: Arc<Mutex<HashMap<String, CacheEntry>>>,
    inflight: Arc<Mutex<HashMap<String, InFlight>>>,
}

impl Default for Cache {
    fn default() -> Self {
        Self::new(CACHE_TTL, CACHE_MAX_ENTRIES)
    }
}

impl Cache {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            ttl,
            stale_ttl: STALE_TTL.max(ttl),
            max_entries: max_entries.max(1),
            entries: Arc::default(),
            inflight: Arc::default(),
        }
    }

    pub fn get_at(&self, key: &str, now: Instant) -> Option<Vec<Candidate>> {
        let mut entries = self.entries.lock().expect("torrentio cache lock");
        let entry = entries.get(key)?;
        let age = now.saturating_duration_since(entry.inserted_at);
        if age < self.ttl {
            return Some(entry.candidates.clone());
        }
        if age >= self.stale_ttl {
            entries.remove(key);
        }
        None
    }

    pub fn get_stale_at(&self, key: &str, now: Instant) -> Option<Vec<Candidate>> {
        let mut entries = self.entries.lock().expect("torrentio cache lock");
        let entry = entries.get(key)?;
        if now.saturating_duration_since(entry.inserted_at) < self.stale_ttl {
            return Some(entry.candidates.clone());
        }
        entries.remove(key);
        None
    }

    pub fn put_at(&self, key: String, candidates: Vec<Candidate>, now: Instant) {
        let mut entries = self.entries.lock().expect("torrentio cache lock");
        entries.retain(|_, entry| now.saturating_duration_since(entry.inserted_at) < self.stale_ttl);
        if !entries.contains_key(&key) && entries.len() >= self.max_entries
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.inserted_at)
                .map(|(oldest_key, _)| oldest_key.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(
            key,
            CacheEntry {
                inserted_at: now,
                candidates,
            },
        );
    }

    async fn get_or_fetch<F, Fut>(&self, key: &str, fetch: F) -> AppResult<Vec<Candidate>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = AppResult<Vec<Candidate>>>,
    {
        if let Some(cached) = self.get_at(key, Instant::now()) {
            return Ok(cached);
        }
        let cell = {
            let mut inflight = self.inflight.lock().expect("torrentio inflight lock");
            inflight.entry(key.to_owned()).or_insert_with(|| Arc::new(OnceCell::new())).clone()
        };
        let result = cell
            .get_or_try_init(|| async {
                let candidates = fetch().await?;
                self.put_at(key.to_owned(), candidates.clone(), Instant::now());
                Ok(candidates)
            })
            .await
            .cloned();
        let mut inflight = self.inflight.lock().expect("torrentio inflight lock");
        if inflight.get(key).is_some_and(|known| Arc::ptr_eq(known, &cell)) {
            inflight.remove(key);
        }
        drop(inflight);
        match result {
            Ok(candidates) => Ok(candidates),
            Err(error) => self.get_stale_at(key, Instant::now()).ok_or(error),
        }
    }
}

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stream {
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
    info_hash: Option<String>,
    file_idx: Option<usize>,
    behavior_hints: Option<BehaviorHints>,
    #[serde(default)]
    sources: Vec<String>,
}

#[derive(Deserialize)]
struct BehaviorHints {
    filename: Option<String>,
}

static SEEDERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"👤\s*(\d+)").expect("valid seeders regex"));
static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"💾\s*([\d.]+)\s*(B|kB|KB|MB|GB|TB)\b").expect("valid size regex"));
static SITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"⚙\u{FE0F}?\s*(.+?)\s*$").expect("valid site regex"));

pub async fn streams(http: &reqwest::Client, cache: &Cache, title: &TitleId) -> AppResult<Vec<Candidate>> {
    let key = title.to_string();
    cache
        .get_or_fetch(&key, || async {
            let kind = if title.is_episode() { "series" } else { "movie" };
            let url = format!("{ADDON}/stream/{kind}/{key}.json");
            let response = http
                .get(url)
                .timeout(TIMEOUT)
                .send()
                .await
                .map_err(|_| unavailable("Torrent search is unavailable."))?;
            if !response.status().is_success() {
                return Err(unavailable(&format!("Torrent search failed with HTTP {}.", response.status().as_u16())));
            }
            let body: Response = response
                .json()
                .await
                .map_err(|_| unavailable("Torrent search returned an unreadable response."))?;
            Ok(body.streams.into_iter().filter_map(|stream| candidate(stream, title)).collect())
        })
        .await
}

fn unavailable(message: &str) -> AppError {
    AppError::new(axum::http::StatusCode::BAD_GATEWAY, message)
}

fn candidate(stream: Stream, title: &TitleId) -> Option<Candidate> {
    let info_hash = valid_info_hash(&stream.info_hash?).ok()?;
    let lines: Vec<&str> = stream.title.lines().map(str::trim).collect();
    let stats_at = lines
        .iter()
        .position(|line| line.contains('👤') || line.contains('💾') || line.contains('⚙'));
    let stats = stats_at.map_or("", |at| lines[at]);
    let language_line = stats_at
        .and_then(|at| lines.get(at + 1))
        .copied()
        .filter(|line| languages::is_flag_line(line));
    let torrent_name = lines.first().copied().unwrap_or_default().to_owned();
    let file_path = stats_at.filter(|at| *at > 1).map(|at| lines[1..at].join(" "));
    let filename = stream.behavior_hints.and_then(|hints| hints.filename);
    let label = stream.name.lines().skip(1).collect::<Vec<_>>().join(" ");
    let text = [Some(torrent_name.as_str()), file_path.as_deref(), filename.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");

    let resolution = label_resolution(&label).or_else(|| video::resolution(&text));
    let hdr = merged_hdr(&label, &text);
    let traits = Traits {
        dolby_vision_without_fallback: video::dolby_vision_without_fallback(&text, &hdr),
        remux: video::is_remux(&text) || label.contains("REMUX"),
        disc_image: video::is_disc_image(&text),
        cam: video::is_cam(&torrent_name) || matches!(label.split(' ').next(), Some("CAM" | "TeleSync" | "TeleCine" | "SCR")),
        three_d: video::is_3d(&label) || video::is_3d(&torrent_name),
    };
    let season_pack = match title {
        TitleId::Episode { season, .. } => episode::coverage(&torrent_name).is_pack_for(*season),
        TitleId::Title(_) => false,
    };
    let trackers = stream
        .sources
        .iter()
        .filter_map(|source| source.strip_prefix("tracker:"))
        .map(str::to_owned)
        .collect();
    Some(Candidate {
        result: TorrentResult {
            info_hash,
            file_index: stream.file_idx,
            name: torrent_name,
            filename,
            resolution,
            hdr,
            video_codec: video::codec(&text).map(str::to_owned),
            audio: audio::audio(&text),
            size_bytes: size_bytes(stats),
            seeders: SEEDERS.captures(stats).and_then(|found| found[1].parse().ok()),
            site: SITE.captures(stats).map(|found| found[1].to_owned()),
            languages: language_line.map(languages::from_flags).unwrap_or_default(),
            season_pack,
            quality_label: String::new(),
            health: SourceHealth::Poor,
            summary: String::new(),
            recommended_reason: None,
            tags: Vec::new(),
        },
        traits,
        trackers,
    })
}

fn label_resolution(label: &str) -> Option<Resolution> {
    match label.split(' ').next()?.to_ascii_lowercase().as_str() {
        "4k" | "2160p" => Some(Resolution::Uhd),
        "2k" | "1440p" => Some(Resolution::Qhd),
        "1080p" => Some(Resolution::FullHd),
        "720p" => Some(Resolution::Hd),
        "576p" | "480p" => Some(Resolution::Sd),
        "360p" | "240p" | "144p" => Some(Resolution::Low),
        _ => None,
    }
}

fn merged_hdr(label: &str, text: &str) -> Vec<Hdr> {
    let mut hdr = video::hdr(text);
    for tag in label.split([' ', '|']).filter(|tag| !tag.is_empty()) {
        let found = match tag {
            "DV" => Hdr::DolbyVision,
            "HDR10+" => Hdr::Hdr10Plus,
            "HDR" => Hdr::Hdr10,
            _ => continue,
        };
        if !hdr.contains(&found) {
            hdr.push(found);
        }
    }
    hdr.sort();
    hdr
}

fn size_bytes(stats: &str) -> Option<u64> {
    let found = SIZE.captures(stats)?;
    let value: f64 = found[1].parse().ok()?;
    let unit: f64 = match &found[2] {
        "B" => 1.0,
        "kB" | "KB" => 1024.0,
        "MB" => 1024f64.powi(2),
        "GB" => 1024f64.powi(3),
        _ => 1024f64.powi(4),
    };
    Some((value * unit).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_candidate(hash: &str) -> Candidate {
        Candidate {
            result: TorrentResult {
                info_hash: hash.to_owned(),
                file_index: Some(0),
                name: hash.to_owned(),
                filename: None,
                resolution: None,
                hdr: Vec::new(),
                video_codec: None,
                audio: None,
                size_bytes: None,
                seeders: Some(10),
                site: None,
                languages: Vec::new(),
                season_pack: false,
                quality_label: String::new(),
                health: SourceHealth::Poor,
                summary: String::new(),
                recommended_reason: None,
                tags: Vec::new(),
            },
            traits: Traits {
                dolby_vision_without_fallback: false,
                remux: false,
                disc_image: false,
                cam: false,
                three_d: false,
            },
            trackers: Vec::new(),
        }
    }

    #[test]
    fn cache_expires_and_evicts_oldest() {
        let start = Instant::now();
        let cache = Cache::new(Duration::from_secs(60), 2);
        cache.put_at("tt0000001".to_owned(), vec![sample_candidate("a")], start);
        cache.put_at("tt0000002".to_owned(), vec![sample_candidate("b")], start + Duration::from_secs(10));
        assert_eq!(cache.get_at("tt0000001", start + Duration::from_secs(59)).map(|v| v.len()), Some(1));
        assert!(cache.get_at("tt0000001", start + Duration::from_secs(60)).is_none());

        cache.put_at("tt0000001".to_owned(), vec![sample_candidate("a")], start + Duration::from_secs(20));
        cache.put_at("tt0000003".to_owned(), vec![sample_candidate("c")], start + Duration::from_secs(30));
        assert!(cache.get_at("tt0000002", start + Duration::from_secs(35)).is_none());
        assert!(cache.get_at("tt0000001", start + Duration::from_secs(35)).is_some());
        assert!(cache.get_at("tt0000003", start + Duration::from_secs(35)).is_some());
    }

    #[tokio::test]
    async fn coalesces_concurrent_fetches_and_falls_back_to_stale_on_error() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let cache = Cache::new(Duration::from_secs(60), 4);
        let calls = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());

        let mut set = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let cache = cache.clone();
            let calls = Arc::clone(&calls);
            let started = Arc::clone(&started);
            let release = Arc::clone(&release);
            set.spawn(async move {
                cache
                    .get_or_fetch("tt1234567", || async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        started.notify_one();
                        release.notified().await;
                        Ok(vec![sample_candidate("a")])
                    })
                    .await
                    .unwrap()
                    .len()
            });
        }
        started.notified().await;
        tokio::task::yield_now().await;
        release.notify_waiters();
        while let Some(result) = set.join_next().await {
            assert_eq!(result.unwrap(), 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let expired = Cache::new(Duration::ZERO, 4);
        expired.put_at("tt1234567".to_owned(), vec![sample_candidate("stale")], Instant::now());
        let fallback = expired
            .get_or_fetch("tt1234567", || async { Err(unavailable("timeout")) })
            .await
            .unwrap();
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].result.info_hash, "stale");
    }
}
