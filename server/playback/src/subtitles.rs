use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use axum::http::StatusCode;
use tokio::io::AsyncReadExt;
use tokio::sync::OnceCell;
use watchit_core::{AppError, AppResult};

use crate::ffmpeg::Tools;
use crate::source::{SourceInput, SourceRef};
use crate::webvtt::{self, MAX_SUBTITLE_BYTES};

const MAX_FILES: usize = 200;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const STALE_PART_AGE: Duration = Duration::from_secs(10 * 60);
const SUBTITLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Limits {
    max_files: usize,
    max_bytes: u64,
    max_age: Duration,
    stale_part_age: Duration,
}

const DEFAULT_LIMITS: Limits = Limits {
    max_files: MAX_FILES,
    max_bytes: MAX_BYTES,
    max_age: MAX_AGE,
    stale_part_age: STALE_PART_AGE,
};

struct StoredSubtitle {
    path: PathBuf,
    bytes: u64,
    last_used: SystemTime,
}

pub struct Subtitles {
    tools: Tools,
    directory: PathBuf,
    in_flight: Mutex<HashMap<PathBuf, Arc<OnceCell<PathBuf>>>>,
    last_used: Mutex<HashMap<PathBuf, SystemTime>>,
}

impl Subtitles {
    pub fn new(tools: Tools, directory: PathBuf) -> Self {
        Self {
            tools,
            directory,
            in_flight: Mutex::new(HashMap::new()),
            last_used: Mutex::new(HashMap::new()),
        }
    }

    pub fn cleanup_startup(&self) {
        let startup_limits = Limits {
            stale_part_age: Duration::ZERO,
            ..DEFAULT_LIMITS
        };
        self.evict_with(startup_limits, SystemTime::now());
    }

    pub fn cleanup(&self) {
        self.evict_with(DEFAULT_LIMITS, SystemTime::now());
    }

    pub async fn webvtt(&self, source: &SourceRef, input: &SourceInput, stream: u32) -> AppResult<PathBuf> {
        let path = cache_path(&self.directory, source, stream)?;
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            self.record_use(&path);
            return Ok(path);
        }
        let cell = self.join_in_flight(&path);
        let _guard = InFlightGuard {
            subtitles: self,
            path: path.clone(),
            cell: cell.clone(),
        };
        let result = cell.get_or_try_init(|| self.extract(input, stream, path.clone())).await.cloned();
        if result.is_ok() {
            self.record_use(&path);
            self.cleanup();
        }
        result
    }

    fn join_in_flight(&self, path: &Path) -> Arc<OnceCell<PathBuf>> {
        self.lock_in_flight().entry(path.to_path_buf()).or_default().clone()
    }

    fn record_use(&self, path: &Path) {
        self.lock_last_used().insert(path.to_path_buf(), SystemTime::now());
    }

    fn is_in_flight(&self, path: &Path) -> bool {
        self.lock_in_flight().contains_key(path)
    }

    fn evict_with(&self, limits: Limits, now: SystemTime) {
        let mut last_used = self.lock_last_used();
        evict_directory(&self.directory, limits, now, |path| self.is_in_flight(path), &mut last_used);
    }

    fn lock_in_flight(&self) -> MutexGuard<'_, HashMap<PathBuf, Arc<OnceCell<PathBuf>>>> {
        self.in_flight.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_last_used(&self) -> MutexGuard<'_, HashMap<PathBuf, SystemTime>> {
        self.last_used.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn extract(&self, input: &SourceInput, stream: u32, path: PathBuf) -> AppResult<PathBuf> {
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            return Ok(path);
        }
        tokio::fs::create_dir_all(&self.directory).await.map_err(AppError::internal)?;
        let partial = path.with_extension("vtt.part");
        let mut partial_guard = PartialFileGuard::new(partial.clone());
        if let Some(fast) = try_direct_convert(input, stream).await? {
            tokio::fs::write(&partial, fast.as_bytes()).await.map_err(AppError::internal)?;
        } else {
            self.extract_with_ffmpeg(input, stream, &partial).await?;
        }
        tokio::fs::rename(&partial, &path).await.map_err(AppError::internal)?;
        partial_guard.disarm();
        Ok(path)
    }

    async fn extract_with_ffmpeg(&self, input: &SourceInput, stream: u32, partial: &Path) -> AppResult<()> {
        match run_ffmpeg_subtitle(&self.tools, input, stream, partial, None).await {
            Ok(()) => Ok(()),
            Err(stderr) if is_encoding_error(&stderr) => {
                run_ffmpeg_subtitle(&self.tools, input, stream, partial, Some("CP1252"))
                    .await
                    .map_err(|retry_stderr| {
                        tracing::warn!(stream, stderr = %retry_stderr.trim(), "subtitle conversion failed after cp1252 retry");
                        AppError::internal(format!("Subtitle {stream} could not be converted."))
                    })
            }
            Err(stderr) => {
                tracing::warn!(stream, stderr = %stderr.trim(), "subtitle conversion failed");
                Err(AppError::internal(format!("Subtitle {stream} could not be converted.")))
            }
        }
    }
}

pub async fn read_raw_subtitle(http: &reqwest::Client, input: &SourceInput) -> AppResult<Vec<u8>> {
    match input {
        SourceInput::File(file_path) => read_bounded_subtitle(file_path).await,
        SourceInput::Url(url) => fetch_bounded_subtitle(http, url).await,
    }
}

async fn fetch_bounded_subtitle(http: &reqwest::Client, url: &str) -> AppResult<Vec<u8>> {
    let mut response = http
        .get(url)
        .timeout(SUBTITLE_TIMEOUT)
        .send()
        .await
        .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "Subtitle source could not be reached."))?;
    if !response.status().is_success() {
        return Err(AppError::new(StatusCode::BAD_GATEWAY, "Subtitle source returned an error."));
    }
    if response.content_length().is_some_and(|length| length > MAX_SUBTITLE_BYTES as u64) {
        return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
    }
    let mut raw = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| AppError::new(StatusCode::BAD_GATEWAY, "Subtitle download failed."))?
    {
        if raw.len() + chunk.len() > MAX_SUBTITLE_BYTES {
            return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
        }
        raw.extend_from_slice(&chunk);
    }
    Ok(raw)
}

async fn read_bounded_subtitle(file_path: &Path) -> AppResult<Vec<u8>> {
    let metadata = tokio::fs::metadata(file_path).await.map_err(AppError::internal)?;
    if metadata.len() > MAX_SUBTITLE_BYTES as u64 {
        return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
    }
    let file = tokio::fs::File::open(file_path).await.map_err(AppError::internal)?;
    let mut raw = Vec::with_capacity((metadata.len() as usize).min(MAX_SUBTITLE_BYTES));
    file.take(MAX_SUBTITLE_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .await
        .map_err(AppError::internal)?;
    if raw.len() > MAX_SUBTITLE_BYTES {
        return Err(AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "Subtitle file is too large."));
    }
    Ok(raw)
}

async fn try_direct_convert(input: &SourceInput, stream: u32) -> AppResult<Option<String>> {
    let SourceInput::File(file_path) = input else {
        return Ok(None);
    };
    if stream != 0 {
        return Ok(None);
    }
    let extension = file_path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("srt") => {
            let raw = read_bounded_subtitle(file_path).await?;
            Ok(Some(webvtt::srt_to_webvtt(&raw)))
        }
        Some("vtt") => {
            let raw = read_bounded_subtitle(file_path).await?;
            Ok(Some(webvtt::normalize_webvtt(&raw)))
        }
        _ => Ok(None),
    }
}

async fn run_ffmpeg_subtitle(
    tools: &Tools,
    input: &SourceInput,
    stream: u32,
    partial: &Path,
    charset: Option<&str>,
) -> Result<(), String> {
    let mut command = tools.ffmpeg();
    command.args(["-hide_banner", "-v", "error"]);
    if let Some(encoding) = charset {
        command.args(["-sub_charenc", encoding]);
    }
    command
        .args([
            "-i",
            &input.ffmpeg_input(),
            "-vn",
            "-an",
            "-dn",
            "-map",
            &format!("0:{stream}"),
            "-c:s",
            "webvtt",
            "-f",
            "webvtt",
            "-y",
        ])
        .arg(partial);
    let output = tokio::time::timeout(SUBTITLE_TIMEOUT, command.output())
        .await
        .map_err(|_| "subtitle conversion timed out".to_owned())?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).into_owned())
}

fn is_encoding_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("invalid utf-8") || lower.contains("sub_charenc")
}

struct PartialFileGuard {
    path: PathBuf,
    active: bool,
}

impl PartialFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for PartialFileGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct InFlightGuard<'a> {
    subtitles: &'a Subtitles,
    path: PathBuf,
    cell: Arc<OnceCell<PathBuf>>,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        let mut in_flight = self.subtitles.lock_in_flight();
        let is_last = in_flight
            .get(&self.path)
            .is_some_and(|entry| Arc::ptr_eq(entry, &self.cell) && Arc::strong_count(entry) <= 2);
        if is_last {
            in_flight.remove(&self.path);
        }
    }
}

fn cache_path(directory: &Path, source: &SourceRef, stream: u32) -> AppResult<PathBuf> {
    if !valid_info_hash(&source.info_hash) {
        return Err(AppError::bad_request("Invalid source identifier."));
    }
    Ok(directory.join(format!("{}-{}-{stream}.vtt", source.info_hash, source.file_index)))
}

fn valid_info_hash(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn evict_directory(
    directory: &Path,
    limits: Limits,
    now: SystemTime,
    is_protected: impl Fn(&Path) -> bool,
    last_used: &mut HashMap<PathBuf, SystemTime>,
) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        last_used.clear();
        return;
    };
    let mut kept = Vec::new();
    let mut existing = HashSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else { continue };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let modified = metadata.modified().unwrap_or(now);
        if name.ends_with(".vtt.part") {
            let target = path.with_extension("");
            let is_stale = now.duration_since(modified).unwrap_or_default() >= limits.stale_part_age;
            if is_stale && !is_protected(&target) {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if !name.ends_with(".vtt") {
            continue;
        }
        let accessed = last_used.get(&path).copied().unwrap_or(modified);
        let expired = now.duration_since(accessed).unwrap_or_default() > limits.max_age;
        if expired && !is_protected(&path) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        existing.insert(path.clone());
        kept.push(StoredSubtitle {
            path,
            bytes: metadata.len(),
            last_used: accessed,
        });
    }
    kept.sort_by_key(|item| item.last_used);
    let mut total_bytes: u64 = kept.iter().map(|item| item.bytes).sum();
    let mut remaining_files = kept.len();
    for item in kept {
        if remaining_files <= limits.max_files && total_bytes <= limits.max_bytes {
            break;
        }
        if is_protected(&item.path) {
            continue;
        }
        if std::fs::remove_file(&item.path).is_ok() {
            total_bytes = total_bytes.saturating_sub(item.bytes);
            remaining_files -= 1;
            existing.remove(&item.path);
        }
    }
    last_used.retain(|path, _| existing.contains(path));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("watchit-subtitles-{label}-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct SeededRng(u64);

    impl SeededRng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
    }

    #[test]
    fn rejects_unsafe_info_hash_paths() {
        let dir = Path::new("subtitles");
        for bad in ["", "../escape", "a/b", r"a\b", "hash with space", "abc..def"] {
            let source = SourceRef {
                info_hash: bad.to_owned(),
                file_index: 0,
            };
            assert!(cache_path(dir, &source, 0).is_err(), "expected rejection for {bad:?}");
        }
        let good = SourceRef {
            info_hash: "0123456789abcdef_ABC-9".to_owned(),
            file_index: 3,
        };
        let path = cache_path(dir, &good, 2).unwrap();
        assert_eq!(path.parent(), Some(dir));
        assert_eq!(path.file_name().unwrap(), "0123456789abcdef_ABC-9-3-2.vtt");
    }

    #[test]
    fn evicts_oldest_by_count_bytes_and_protects_in_flight() {
        let dir = TempDir::new("lru");
        let now = SystemTime::now();
        let mut last_used = HashMap::new();
        let mut paths = Vec::new();
        for index in 0..5 {
            let path = dir.0.join(format!("hash-{index}-0.vtt"));
            std::fs::write(&path, vec![b'x'; 100]).unwrap();
            last_used.insert(path.clone(), now - Duration::from_secs((5 - index) * 60));
            paths.push(path);
        }
        let stale_part = dir.0.join("orphan-0-0.vtt.part");
        std::fs::write(&stale_part, b"partial").unwrap();

        let mut protected = HashSet::new();
        protected.insert(paths[0].clone());

        let limits = Limits {
            max_files: 3,
            max_bytes: 250,
            max_age: Duration::from_secs(3600),
            stale_part_age: Duration::ZERO,
        };
        evict_directory(&dir.0, limits, now, |path| protected.contains(path), &mut last_used);

        assert!(!stale_part.exists());
        assert!(paths[0].exists());
        assert!(!paths[1].exists());
        assert!(!paths[2].exists());
        assert!(!paths[3].exists());
        assert!(paths[4].exists());
        assert_eq!(last_used.len(), 2);
    }

    #[test]
    fn property_eviction_enforces_count_and_byte_bounds() {
        let mut rng = SeededRng(0x1234_abcd_5678_ef90);
        for round in 0..20 {
            let dir = TempDir::new(&format!("prop-{round}"));
            let now = SystemTime::now();
            let mut last_used = HashMap::new();
            let count = (rng.next_u64() % 18) as usize + 1;
            for index in 0..count {
                let path = dir.0.join(format!("item-{index}-0.vtt"));
                let size = ((rng.next_u64() % 400) + 10) as usize;
                std::fs::write(&path, vec![b'a'; size]).unwrap();
                let age = Duration::from_secs(rng.next_u64() % 1000);
                last_used.insert(path, now - age);
            }
            let max_files = ((rng.next_u64() % 8) + 1) as usize;
            let max_bytes = (rng.next_u64() % 1500) + 450;
            let limits = Limits {
                max_files,
                max_bytes,
                max_age: Duration::from_secs(600),
                stale_part_age: Duration::ZERO,
            };
            evict_directory(&dir.0, limits, now, |_| false, &mut last_used);

            let remaining: Vec<_> = std::fs::read_dir(&dir.0)
                .unwrap()
                .flatten()
                .map(|entry| entry.metadata().unwrap().len())
                .collect();
            let total_bytes: u64 = remaining.iter().sum();
            assert!(remaining.len() <= max_files);
            assert!(total_bytes <= max_bytes);
            assert_eq!(last_used.len(), remaining.len());
        }
    }

    #[tokio::test]
    async fn direct_converts_local_cp1252_srt_without_spawning_ffmpeg() {
        let dir = TempDir::new("direct-srt");
        let srt_path = dir.0.join("movie.srt");
        std::fs::write(&srt_path, b"1\r\n00:00:01,500 --> 00:00:03,250\r\nCaf\xE9\r\n").unwrap();
        let cache_dir = dir.0.join("cache");
        let subtitles = Subtitles::new(Tools::in_dir(&dir.0.join("missing-ffmpeg")), cache_dir);
        let source = SourceRef {
            info_hash: "abcdef0123456789".into(),
            file_index: 2,
        };
        let vtt_path = subtitles.webvtt(&source, &SourceInput::File(srt_path), 0).await.unwrap();
        let contents = std::fs::read_to_string(&vtt_path).unwrap();
        assert_eq!(contents, "WEBVTT\n\n1\n00:00:01.500 --> 00:00:03.250\nCaf\u{00E9}\n");
    }

    #[test]
    fn startup_cleanup_preserves_in_flight_partial_files() {
        let dir = TempDir::new("startup-race");
        let orphan_part = dir.0.join("orphan-0-0.vtt.part");
        std::fs::write(&orphan_part, b"orphan").unwrap();
        let active_target = dir.0.join("active-0-0.vtt");
        let active_part = dir.0.join("active-0-0.vtt.part");
        std::fs::write(&active_part, b"active").unwrap();

        let subtitles = Subtitles::new(Tools::in_dir(&dir.0.join("missing-ffmpeg")), dir.0.clone());
        let _in_flight = subtitles.join_in_flight(&active_target);
        subtitles.cleanup_startup();
        assert!(!orphan_part.exists());
        assert!(active_part.exists());
    }

    #[tokio::test]
    async fn direct_convert_rejects_oversized_subtitle_files() {
        let dir = TempDir::new("oversized");
        let srt_path = dir.0.join("huge.srt");
        let file = std::fs::File::create(&srt_path).unwrap();
        file.set_len(MAX_SUBTITLE_BYTES as u64 + 1).unwrap();
        drop(file);

        let error = try_direct_convert(&SourceInput::File(srt_path), 0).await.unwrap_err();
        assert_eq!(error.status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn partial_file_guard_removes_partial_on_drop_unless_disarmed() {
        let dir = TempDir::new("partial-guard");
        let dropped_part = dir.0.join("cancelled.vtt.part");
        std::fs::write(&dropped_part, b"partial").unwrap();
        {
            let _guard = PartialFileGuard::new(dropped_part.clone());
        }
        assert!(!dropped_part.exists());

        let kept_part = dir.0.join("finished.vtt.part");
        std::fs::write(&kept_part, b"finished").unwrap();
        {
            let mut guard = PartialFileGuard::new(kept_part.clone());
            guard.disarm();
        }
        assert!(kept_part.exists());
    }
}
