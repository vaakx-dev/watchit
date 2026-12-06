use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

use crate::probe::Chapter;

const INTRODB_URL: &str = "https://api.introdb.app/segments";
const INTRODB_TIMEOUT: Duration = Duration::from_secs(3);
const CACHE_CAPACITY: usize = 256;
const HIT_TTL: Duration = Duration::from_secs(30 * 60);
const MISS_TTL: Duration = Duration::from_secs(5 * 60);
const MIN_SEGMENT_SECS: f64 = 5.0;
const MAX_SEGMENT_SECS: f64 = 600.0;
const MAX_RECAP_START_SECS: f64 = 600.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitleKey {
    Movie { imdb_id: String },
    Episode { imdb_id: String, season: u32, episode: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "playback/")]
pub enum SkipSegmentKind {
    Intro,
    Recap,
    Credits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "playback/")]
pub enum SkipSegmentSource {
    Chapters,
    Introdb,
    Aniskip,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "playback/")]
pub struct SkipSegment {
    pub kind: SkipSegmentKind,
    pub start_secs: f64,
    pub end_secs: f64,
    pub source: SkipSegmentSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "playback/")]
pub struct SkipSegmentsResponse {
    pub segments: Vec<SkipSegment>,
}

struct CachedEntry {
    segments: Vec<SkipSegment>,
    expires_at: Instant,
}

pub struct SkipSegments {
    http: reqwest::Client,
    cache: Mutex<HashMap<String, CachedEntry>>,
}

impl SkipSegments {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub async fn for_title(
        &self,
        title_id: &str,
        chapters: &[Chapter],
        duration: Option<f64>,
    ) -> AppResult<SkipSegmentsResponse> {
        let key = parse_title_id(title_id).ok_or_else(|| AppError::bad_request("Invalid title id."))?;
        let from_chapters = segments_from_chapters(chapters, duration);
        let has_all_kinds = has_kind(&from_chapters, SkipSegmentKind::Intro)
            && has_kind(&from_chapters, SkipSegmentKind::Recap)
            && has_kind(&from_chapters, SkipSegmentKind::Credits);
        let from_remote = match key {
            TitleKey::Episode { imdb_id, season, episode } if !has_all_kinds => {
                self.introdb_cached(title_id, &imdb_id, season, episode).await
            }
            _ => Vec::new(),
        };
        Ok(SkipSegmentsResponse {
            segments: merge_segments(from_chapters, from_remote),
        })
    }

    async fn introdb_cached(&self, title_id: &str, imdb_id: &str, season: u32, episode: u32) -> Vec<SkipSegment> {
        if let Some(cached) = self.read_cache(title_id) {
            return cached;
        }
        let fetched = fetch_introdb(&self.http, imdb_id, season, episode).await;
        self.write_cache(title_id, fetched.clone());
        fetched
    }

    fn read_cache(&self, key: &str) -> Option<Vec<SkipSegment>> {
        let now = Instant::now();
        let mut cache = self.lock_cache();
        let entry = cache.get(key)?;
        if entry.expires_at > now {
            return Some(entry.segments.clone());
        }
        cache.remove(key);
        None
    }

    fn write_cache(&self, key: &str, segments: Vec<SkipSegment>) {
        let now = Instant::now();
        let ttl = if segments.is_empty() { MISS_TTL } else { HIT_TTL };
        let mut cache = self.lock_cache();
        cache.retain(|_, entry| entry.expires_at > now);
        while cache.len() >= CACHE_CAPACITY {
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
            CachedEntry {
                segments,
                expires_at: now + ttl,
            },
        );
    }

    fn lock_cache(&self) -> MutexGuard<'_, HashMap<String, CachedEntry>> {
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub fn parse_title_id(value: &str) -> Option<TitleKey> {
    let mut parts = value.split(':');
    let imdb = parts.next()?;
    if !is_imdb_id(imdb) {
        return None;
    }
    let Some(season_raw) = parts.next() else {
        return Some(TitleKey::Movie {
            imdb_id: imdb.to_owned(),
        });
    };
    let episode_raw = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let season: u32 = parse_digits(season_raw)?;
    let episode: u32 = parse_digits(episode_raw)?;
    if episode == 0 {
        return None;
    }
    Some(TitleKey::Episode {
        imdb_id: imdb.to_owned(),
        season,
        episode,
    })
}

fn is_imdb_id(value: &str) -> bool {
    let Some(digits) = value.strip_prefix("tt") else {
        return false;
    };
    (7..=12).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_digits(value: &str) -> Option<u32> {
    if value.is_empty() || value.len() > 5 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub fn segments_from_chapters(chapters: &[Chapter], duration: Option<f64>) -> Vec<SkipSegment> {
    let mut recap = None;
    let mut intro = None;
    let mut credits = None;
    for chapter in chapters {
        let Some(title) = chapter.title.as_deref() else {
            continue;
        };
        if !valid_span(chapter.start_secs, chapter.end_secs) {
            continue;
        }
        let Some(kind) = classify_chapter(title, chapter.start_secs, duration) else {
            continue;
        };
        let segment = SkipSegment {
            kind,
            start_secs: chapter.start_secs,
            end_secs: chapter.end_secs,
            source: SkipSegmentSource::Chapters,
        };
        match kind {
            SkipSegmentKind::Recap if recap.is_none() => recap = Some(segment),
            SkipSegmentKind::Intro if intro.is_none() => intro = Some(segment),
            SkipSegmentKind::Credits => credits = Some(segment),
            _ => {}
        }
    }
    let mut result = Vec::new();
    if let Some(segment) = recap {
        result.push(segment);
    }
    if let Some(segment) = intro {
        result.push(segment);
    }
    if let Some(segment) = credits {
        result.push(segment);
    }
    result.sort_by(|left, right| left.start_secs.total_cmp(&right.start_secs));
    result
}

fn classify_chapter(title: &str, start_secs: f64, duration: Option<f64>) -> Option<SkipSegmentKind> {
    let normalized = normalize_chapter_title(title);
    if normalized.is_empty() || normalized.contains("cold open") {
        return None;
    }
    if is_recap_title(&normalized) && start_secs <= MAX_RECAP_START_SECS {
        return Some(SkipSegmentKind::Recap);
    }
    if is_intro_title(&normalized) {
        return Some(SkipSegmentKind::Intro);
    }
    if is_credits_title(&normalized) && plausible_credits_start(start_secs, duration) {
        return Some(SkipSegmentKind::Credits);
    }
    None
}

fn normalize_chapter_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch.to_ascii_lowercase() } else { ' ' })
        .collect();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    let trimmed = match tokens.first() {
        Some(first) if first.bytes().all(|byte| byte.is_ascii_digit()) && tokens.len() > 1 => &tokens[1..],
        _ => &tokens[..],
    };
    trimmed.join(" ")
}

fn is_recap_title(normalized: &str) -> bool {
    matches!(normalized, "recap" | "previously" | "summary" | "last time")
        || normalized.starts_with("previously on")
        || normalized.starts_with("recap ")
        || normalized.ends_with(" recap")
}

fn is_intro_title(normalized: &str) -> bool {
    matches!(
        normalized,
        "intro"
            | "opening"
            | "op"
            | "opening credits"
            | "opening theme"
            | "opening sequence"
            | "opening titles"
            | "main title"
            | "main titles"
            | "title sequence"
            | "theme"
            | "theme song"
    ) || normalized.starts_with("opening ")
        || normalized.starts_with("op ")
        || normalized.starts_with("intro ")
}

fn is_credits_title(normalized: &str) -> bool {
    matches!(
        normalized,
        "credits"
            | "end credits"
            | "closing credits"
            | "ending"
            | "ed"
            | "ending theme"
            | "ending credits"
            | "outro"
            | "end titles"
            | "closing"
    ) || normalized.starts_with("ending ")
        || normalized.starts_with("ed ")
        || normalized.starts_with("end credits")
        || normalized.ends_with(" credits")
}

fn plausible_credits_start(start_secs: f64, duration: Option<f64>) -> bool {
    match duration {
        Some(total) if total > 0.0 => start_secs >= total * 0.5,
        _ => start_secs >= 60.0,
    }
}

fn valid_span(start_secs: f64, end_secs: f64) -> bool {
    if !start_secs.is_finite() || !end_secs.is_finite() || start_secs < 0.0 || end_secs <= start_secs {
        return false;
    }
    let length = end_secs - start_secs;
    (MIN_SEGMENT_SECS..=MAX_SEGMENT_SECS).contains(&length)
}

fn has_kind(segments: &[SkipSegment], kind: SkipSegmentKind) -> bool {
    segments.iter().any(|segment| segment.kind == kind)
}

fn merge_segments(chapters: Vec<SkipSegment>, remote: Vec<SkipSegment>) -> Vec<SkipSegment> {
    let mut merged = chapters;
    for segment in remote {
        if !has_kind(&merged, segment.kind) {
            merged.push(segment);
        }
    }
    merged.sort_by(|left, right| left.start_secs.total_cmp(&right.start_secs));
    merged
}

#[derive(Deserialize)]
struct IntroDbObject {
    intro: Option<IntroDbSpan>,
    recap: Option<IntroDbSpan>,
    outro: Option<IntroDbSpan>,
    credits: Option<IntroDbSpan>,
    #[serde(default)]
    segments: Vec<IntroDbListItem>,
}

#[derive(Deserialize)]
struct IntroDbSpan {
    start_sec: Option<f64>,
    end_sec: Option<f64>,
    start_secs: Option<f64>,
    end_secs: Option<f64>,
    start_ms: Option<f64>,
    end_ms: Option<f64>,
}

#[derive(Deserialize)]
struct IntroDbListItem {
    #[serde(alias = "type", alias = "kind", alias = "segment_type")]
    kind: Option<String>,
    #[serde(flatten)]
    span: IntroDbSpan,
}

impl IntroDbSpan {
    fn bounds(&self) -> Option<(f64, f64)> {
        let start = self
            .start_sec
            .or(self.start_secs)
            .or_else(|| self.start_ms.map(|ms| ms / 1000.0))?;
        let end = self
            .end_sec
            .or(self.end_secs)
            .or_else(|| self.end_ms.map(|ms| ms / 1000.0))?;
        valid_span(start, end).then_some((start, end))
    }
}

async fn fetch_introdb(http: &reqwest::Client, imdb_id: &str, season: u32, episode: u32) -> Vec<SkipSegment> {
    let request = http
        .get(INTRODB_URL)
        .query(&[
            ("imdb_id", imdb_id.to_owned()),
            ("season", season.to_string()),
            ("episode", episode.to_string()),
        ])
        .timeout(INTRODB_TIMEOUT);
    let Ok(response) = request.send().await else {
        return Vec::new();
    };
    if !response.status().is_success() {
        return Vec::new();
    }
    let Ok(body) = response.bytes().await else {
        return Vec::new();
    };
    parse_introdb(&body)
}

fn parse_introdb(bytes: &[u8]) -> Vec<SkipSegment> {
    let mut found = Vec::new();
    if let Ok(object) = serde_json::from_slice::<IntroDbObject>(bytes) {
        push_span(&mut found, SkipSegmentKind::Recap, object.recap.as_ref());
        push_span(&mut found, SkipSegmentKind::Intro, object.intro.as_ref());
        push_span(&mut found, SkipSegmentKind::Credits, object.outro.as_ref().or(object.credits.as_ref()));
        for item in object.segments {
            if let Some(kind) = item.kind.as_deref().and_then(parse_remote_kind) {
                push_span(&mut found, kind, Some(&item.span));
            }
        }
    } else if let Ok(items) = serde_json::from_slice::<Vec<IntroDbListItem>>(bytes) {
        for item in items {
            if let Some(kind) = item.kind.as_deref().and_then(parse_remote_kind) {
                push_span(&mut found, kind, Some(&item.span));
            }
        }
    }
    found.sort_by(|left, right| left.start_secs.total_cmp(&right.start_secs));
    found
}

fn push_span(out: &mut Vec<SkipSegment>, kind: SkipSegmentKind, span: Option<&IntroDbSpan>) {
    if has_kind(out, kind) {
        return;
    }
    if let Some((start_secs, end_secs)) = span.and_then(IntroDbSpan::bounds) {
        out.push(SkipSegment {
            kind,
            start_secs,
            end_secs,
            source: SkipSegmentSource::Introdb,
        });
    }
}

fn parse_remote_kind(raw: &str) -> Option<SkipSegmentKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "intro" | "op" | "opening" => Some(SkipSegmentKind::Intro),
        "recap" => Some(SkipSegmentKind::Recap),
        "outro" | "credits" | "ed" | "ending" => Some(SkipSegmentKind::Credits),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(title: &str, start_secs: f64, end_secs: f64) -> Chapter {
        Chapter {
            title: Some(title.to_owned()),
            start_secs,
            end_secs,
        }
    }

    #[test]
    fn parses_movie_and_episode_title_ids() {
        assert_eq!(
            parse_title_id("tt1234567"),
            Some(TitleKey::Movie {
                imdb_id: "tt1234567".into()
            })
        );
        assert_eq!(
            parse_title_id("tt0944947:1:9"),
            Some(TitleKey::Episode {
                imdb_id: "tt0944947".into(),
                season: 1,
                episode: 9
            })
        );
        assert_eq!(parse_title_id("tt1234567:1:0"), None);
        assert_eq!(parse_title_id("tt123"), None);
        assert_eq!(parse_title_id("tt1234567:1"), None);
        assert_eq!(parse_title_id("../etc/passwd"), None);
    }

    #[test]
    fn classifies_chapters_into_recap_intro_and_credits() {
        let chapters = vec![
            chapter("01. Previously On", 0.0, 45.0),
            chapter("02. Cold Open", 45.0, 120.0),
            chapter("03. Opening Credits", 120.0, 210.0),
            chapter("04. Act I", 210.0, 1500.0),
            chapter("05. End Credits", 2500.0, 2620.0),
        ];
        let segments = segments_from_chapters(&chapters, Some(2640.0));
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].kind, SkipSegmentKind::Recap);
        assert_eq!(segments[0].start_secs, 0.0);
        assert_eq!(segments[1].kind, SkipSegmentKind::Intro);
        assert_eq!(segments[1].start_secs, 120.0);
        assert_eq!(segments[2].kind, SkipSegmentKind::Credits);
        assert_eq!(segments[2].start_secs, 2500.0);
        assert!(segments.iter().all(|segment| segment.source == SkipSegmentSource::Chapters));
    }

    #[test]
    fn parses_introdb_object_and_array_payloads() {
        let object_json = br#"{
            "imdb_id": "tt0944947",
            "season": 1,
            "episode": 1,
            "recap": { "start_ms": 0, "end_ms": 30000 },
            "intro": { "start_sec": 60.5, "end_sec": 150.25 },
            "outro": { "start_sec": 3200.0, "end_sec": 3320.0 }
        }"#;
        let parsed = parse_introdb(object_json);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].kind, SkipSegmentKind::Recap);
        assert_eq!(parsed[0].end_secs, 30.0);
        assert_eq!(parsed[1].kind, SkipSegmentKind::Intro);
        assert_eq!(parsed[1].start_secs, 60.5);
        assert_eq!(parsed[2].kind, SkipSegmentKind::Credits);
        assert_eq!(parsed[2].start_secs, 3200.0);

        let array_json = br#"{
            "segments": [
                { "type": "op", "start_secs": 90.0, "end_secs": 180.0 },
                { "type": "ed", "start_secs": 1300.0, "end_secs": 1390.0 }
            ]
        }"#;
        let parsed_array = parse_introdb(array_json);
        assert_eq!(parsed_array.len(), 2);
        assert_eq!(parsed_array[0].kind, SkipSegmentKind::Intro);
        assert_eq!(parsed_array[1].kind, SkipSegmentKind::Credits);
    }

    #[test]
    fn merge_prefers_chapters_and_fills_missing_kinds_from_remote() {
        let chapters = vec![SkipSegment {
            kind: SkipSegmentKind::Intro,
            start_secs: 100.0,
            end_secs: 190.0,
            source: SkipSegmentSource::Chapters,
        }];
        let remote = vec![
            SkipSegment {
                kind: SkipSegmentKind::Intro,
                start_secs: 95.0,
                end_secs: 185.0,
                source: SkipSegmentSource::Introdb,
            },
            SkipSegment {
                kind: SkipSegmentKind::Credits,
                start_secs: 2400.0,
                end_secs: 2520.0,
                source: SkipSegmentSource::Introdb,
            },
        ];
        let merged = merge_segments(chapters, remote);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].source, SkipSegmentSource::Chapters);
        assert_eq!(merged[0].start_secs, 100.0);
        assert_eq!(merged[1].kind, SkipSegmentKind::Credits);
        assert_eq!(merged[1].source, SkipSegmentSource::Introdb);
    }
}
