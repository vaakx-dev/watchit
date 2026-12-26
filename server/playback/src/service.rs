use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use tokio::sync::OnceCell;
use watchit_core::{AppError, AppResult, Background, Context, StreamTokens, Viewer};

use crate::api::{CreateSession, Mode, PlaybackSession, Player};
use crate::cache::BoundedCache;
use crate::decide::{VideoPlan, decide};
use crate::external::{self, ExternalSubtitle};
use crate::ffmpeg::{Encoders, Tools, detect};
use crate::hls::{Job, Recipe, segment_at, vod_playlist};
use crate::keyframes::keyframes;
use crate::opensubtitles::{OpenSubtitles, RemoteSubtitlesResponse};
use crate::probe::{Media, probe};
use crate::segments::{SkipSegments, SkipSegmentsResponse};
use crate::session::{Session, SessionParts};
use crate::source::{SourceInput, SourceRef, SourceResolver};
use crate::subtitles::{Subtitles, read_raw_subtitle};
use crate::urls::{
    EXTERNAL_SUBTITLE_FETCH_PATH, raw_path, session_prefix, sidecar_extension,
    tokenized_external_fetch_url,
};
use crate::webvtt;

const SWEEP_EVERY: Duration = Duration::from_secs(15);
const JOB_IDLE: Duration = Duration::from_secs(60);
const SESSION_IDLE: Duration = Duration::from_secs(60 * 60);
const MEDIA_CACHE_CAPACITY: usize = 64;
const KEYFRAME_CACHE_CAPACITY: usize = 64;
const SUBTITLE_CLEANUP_SWEEPS: u32 = 40;
const STALE_SESSIONS_PREFIX: &str = "sessions-stale-";
const DISCARD_RETRY_DELAYS: [Duration; 6] = [
    Duration::from_millis(100),
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubtitleFormat {
    Vtt,
    Srt,
    Ass,
    Ssa,
}

impl SubtitleFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Vtt => "vtt",
            Self::Srt => "srt",
            Self::Ass => "ass",
            Self::Ssa => "ssa",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Vtt => "text/vtt; charset=utf-8",
            Self::Srt => "application/x-subrip; charset=utf-8",
            Self::Ass | Self::Ssa => "text/x-ssa; charset=utf-8",
        }
    }
}

pub enum SubtitlePayload {
    File {
        path: PathBuf,
        content_type: &'static str,
    },
    Bytes {
        body: Vec<u8>,
        content_type: &'static str,
    },
}

struct NewSession {
    id: String,
    request: CreateSession,
    input: SourceInput,
    media: Arc<Media>,
    mode: Mode,
    job: Option<Job>,
    external: Vec<ExternalSubtitle>,
}

struct HlsStart<'a> {
    id: &'a str,
    source: &'a SourceRef,
    input: &'a SourceInput,
    media: &'a Media,
    decision: &'a crate::decide::Decision,
    encoders: Encoders,
    start_seconds: Option<f64>,
}

pub struct Playback {
    tools: Tools,
    background: Background,
    sessions_dir: PathBuf,
    sources: Arc<dyn SourceResolver>,
    tokens: StreamTokens,
    http: reqwest::Client,
    encoders: OnceCell<Encoders>,
    media: Arc<BoundedCache<SourceRef, Arc<Media>>>,
    keyframes: BoundedCache<SourceRef, Option<Vec<f64>>>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    subtitles: Arc<Subtitles>,
    segments: SkipSegments,
    opensubtitles: OpenSubtitles,
    sweep_count: AtomicU32,
}

impl Playback {
    pub fn open(context: &Context, sources: Arc<dyn SourceResolver>, ffmpeg_dir: &Path) -> AppResult<Arc<Self>> {
        let tools = Tools::in_dir(ffmpeg_dir);
        let work_dir = context.paths.folder("playback")?;
        let sessions_dir = work_dir.join("sessions");
        let stale_entries = detach_stale_sessions(&work_dir, &sessions_dir);
        std::fs::create_dir_all(&sessions_dir)?;
        let subtitles = Arc::new(Subtitles::new(tools.clone(), work_dir.join("subtitles")));
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let playback = Arc::new(Self {
            subtitles,
            segments: SkipSegments::new(http.clone()),
            opensubtitles: OpenSubtitles::new(),
            tools,
            background: context.background.clone(),
            sessions_dir,
            sources,
            tokens: context.tokens.clone(),
            http,
            encoders: OnceCell::new(),
            media: Arc::new(BoundedCache::new(MEDIA_CACHE_CAPACITY)),
            keyframes: BoundedCache::new(KEYFRAME_CACHE_CAPACITY),
            sessions: Mutex::default(),
            sweep_count: AtomicU32::new(0),
        });
        let cleanup_subtitles = Arc::clone(&playback.subtitles);
        context.background.spawn(async move {
            cleanup_stale_sessions(&work_dir, stale_entries).await;
            let _ = tokio::task::spawn_blocking(move || cleanup_subtitles.cleanup_startup()).await;
        });
        context.background.spawn(sweep(Arc::downgrade(&playback), context.background.stopping()));
        Ok(playback)
    }

    pub async fn create(&self, viewer: &Viewer, request: CreateSession) -> AppResult<PlaybackSession> {
        if !self.tools.available() || request.client.player == Player::Mpv {
            return self.create_direct_session(viewer, request).await;
        }
        self.create_probed_session(viewer, request).await
    }

    async fn create_direct_session(&self, viewer: &Viewer, request: CreateSession) -> AppResult<PlaybackSession> {
        let source = request.source.clone();
        let (input, external) = tokio::join!(
            self.sources.resolve(viewer, &source),
            self.external_subtitles(viewer, &source),
        );
        let input = input?;
        let media = match self.media.get_cached(&source) {
            Some(cached) => cached,
            None => {
                if self.tools.available() && matches!(input, SourceInput::File(_)) {
                    let media_cache = Arc::clone(&self.media);
                    let tools = self.tools.clone();
                    let source_key = source.clone();
                    let input_clone = input.clone();
                    self.background.spawn(async move {
                        let _ = media_cache
                            .get_or_try_init(&source_key, || async { probe(&tools, &input_clone).await.map(Arc::new) })
                            .await;
                    });
                }
                Arc::new(Media::direct_fallback())
            }
        };
        let id = uuid::Uuid::new_v4().simple().to_string();
        tracing::info!(session = %id, title = %request.title_id, mode = ?Mode::Direct, "playback session");
        Ok(self.register_session(
            viewer,
            NewSession {
                id,
                request,
                input,
                media,
                mode: Mode::Direct,
                job: None,
                external,
            },
        ))
    }

    async fn create_probed_session(&self, viewer: &Viewer, request: CreateSession) -> AppResult<PlaybackSession> {
        let source = request.source.clone();
        let (resolved, external) = tokio::join!(
            self.resolve_and_probe(viewer, &source),
            self.external_subtitles(viewer, &source),
        );
        let (input, media) = resolved?;
        let (decision, encoders) = self.decide_session(&media, &request).await?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        tracing::info!(session = %id, title = %request.title_id, mode = ?decision.mode, reasons = ?decision.reasons, "playback session");
        let job = match decision.mode {
            Mode::Direct => None,
            _ => Some(
                self.start_hls_job(HlsStart {
                    id: &id,
                    source: &source,
                    input: &input,
                    media: &media,
                    decision: &decision,
                    encoders,
                    start_seconds: request.start_seconds,
                })
                .await?,
            ),
        };
        Ok(self.register_session(
            viewer,
            NewSession {
                id,
                request,
                input,
                media,
                mode: decision.mode,
                job,
                external,
            },
        ))
    }

    async fn decide_session(&self, media: &Media, request: &CreateSession) -> AppResult<(crate::decide::Decision, Encoders)> {
        let cached = self.encoders.get().copied();
        let mut encoders = cached.unwrap_or_default();
        let mut decision = decide(media, request, encoders)?;
        if cached.is_none() && matches!(decision.video, Some(VideoPlan::Encode(_))) {
            encoders = *self.encoders.get_or_init(|| detect(&self.tools)).await;
            decision = decide(media, request, encoders)?;
        }
        Ok((decision, encoders))
    }

    async fn start_hls_job(&self, start: HlsStart<'_>) -> AppResult<Job> {
        let copies_video = matches!(start.decision.video, Some(VideoPlan::Copy));
        let keyframes = if copies_video {
            self.keyframes
                .get_or_try_init(start.source, || async { Ok(keyframes(&self.http, start.input, start.media).await) })
                .await?
        } else {
            None
        };
        let recipe = Recipe::new(start.input.clone(), start.media, start.decision, keyframes, start.encoders)?;
        let first = segment_at(&recipe.segments, start.start_seconds.unwrap_or(0.0));
        let session_dir = self.sessions_dir.join(start.id);
        match Job::start(recipe, self.tools.clone(), self.background.clone(), session_dir.clone(), first) {
            Ok(job) => Ok(job),
            Err(error) => {
                let _ = tokio::fs::remove_dir_all(&session_dir).await;
                Err(error)
            }
        }
    }

    fn register_session(&self, viewer: &Viewer, new_session: NewSession) -> PlaybackSession {
        let NewSession {
            id,
            request,
            input,
            media,
            mode,
            job,
            external,
        } = new_session;
        let converts_subtitles = self.tools.available() && request.client.player == Player::Browser;
        let source = request.source;
        let token = self.tokens.mint(viewer.profile, &session_prefix(&id));
        let direct_url = self.tokens.url(viewer.profile, &raw_path(&source));
        let parts = SessionParts {
            id: id.clone(),
            title_id: request.title_id,
            owner: viewer.profile,
            source,
            input,
            media,
            mode,
            job,
            token,
            direct_url,
            converts_subtitles,
            external,
        };
        let session = Session::new(parts);
        let response = session.response.clone();
        self.lock_sessions().insert(id, Arc::new(session));
        response
    }

    async fn resolve_and_probe(&self, viewer: &Viewer, source: &SourceRef) -> AppResult<(SourceInput, Arc<Media>)> {
        let input = self.sources.resolve(viewer, source).await?;
        let media = self
            .media
            .get_or_try_init(source, || async { probe(&self.tools, &input).await.map(Arc::new) })
            .await?;
        Ok((input, media))
    }

    pub fn delete(&self, viewer: &Viewer, id: &str) -> AppResult<()> {
        let mut sessions = self.lock_sessions();
        let owned = sessions.get(id).is_some_and(|session| session.owner == viewer.profile || viewer.admin);
        if !owned {
            return Err(not_found());
        }
        if let Some(session) = sessions.remove(id) {
            self.discard(session);
        }
        Ok(())
    }

    pub fn playlist(&self, id: &str) -> AppResult<String> {
        let session = self.session(id)?;
        let job = session.job.as_ref().ok_or_else(not_found)?;
        Ok(vod_playlist(job.segments(), &session.token))
    }

    pub async fn init(&self, id: &str) -> AppResult<Vec<u8>> {
        let session = self.session(id)?;
        let job = session.job.as_ref().ok_or_else(not_found)?;
        let init = job.init().await?.to_vec();
        session.touch();
        Ok(init)
    }

    pub async fn segment(&self, id: &str, index: usize) -> AppResult<PathBuf> {
        let session = self.session(id)?;
        let job = session.job.as_ref().ok_or_else(not_found)?;
        if index >= job.segments().len() {
            return Err(not_found());
        }
        let path = job.segment(index).await;
        session.touch();
        path
    }

    async fn external_subtitles(&self, viewer: &Viewer, source: &SourceRef) -> Vec<ExternalSubtitle> {
        let Ok(files) = self.sources.files(&source.info_hash).await else {
            return Vec::new();
        };
        let viewer = *viewer;
        let mut tasks = tokio::task::JoinSet::new();
        for (offset, candidate) in external::matching(&files, source.file_index).into_iter().enumerate() {
            let sources = Arc::clone(&self.sources);
            let subtitle_source = SourceRef {
                info_hash: source.info_hash.clone(),
                file_index: candidate.file_index,
            };
            tasks.spawn(async move {
                let input = sources.resolve(&viewer, &subtitle_source).await.ok()?;
                Some((
                    offset,
                    ExternalSubtitle {
                        index: external::FIRST_INDEX + offset as u32,
                        source: subtitle_source,
                        input,
                        language: candidate.language,
                        title: candidate.title,
                        codec: candidate.codec,
                    },
                ))
            });
        }
        let mut resolved = Vec::new();
        while let Some(result) = tasks.join_next().await {
            if let Ok(Some(item)) = result {
                resolved.push(item);
            }
        }
        resolved.sort_by_key(|(offset, _)| *offset);
        resolved.into_iter().map(|(_, subtitle)| subtitle).collect()
    }

    pub async fn subtitle(&self, id: &str, stream: u32, format: SubtitleFormat) -> AppResult<SubtitlePayload> {
        let session = self.session(id)?;
        if let Some(subtitle) = session.external.iter().find(|subtitle| subtitle.index == stream) {
            return self.serve_external_subtitle(subtitle, format).await;
        }
        if format != SubtitleFormat::Vtt {
            return Err(not_found());
        }
        let listed = session
            .response
            .subtitle_tracks
            .iter()
            .any(|track| track.index == stream && track.url.is_some());
        if !listed {
            return Err(not_found());
        }
        let path = self.subtitles.webvtt(&session.source, &session.input, stream).await?;
        Ok(SubtitlePayload::File {
            path,
            content_type: format.content_type(),
        })
    }

    async fn serve_external_subtitle(&self, subtitle: &ExternalSubtitle, format: SubtitleFormat) -> AppResult<SubtitlePayload> {
        if format == SubtitleFormat::Vtt {
            if self.tools.available() || matches!(subtitle.input, SourceInput::File(_)) {
                let path = self.subtitles.webvtt(&subtitle.source, &subtitle.input, 0).await?;
                return Ok(SubtitlePayload::File {
                    path,
                    content_type: format.content_type(),
                });
            }
            let raw = read_raw_subtitle(&self.http, &subtitle.input).await?;
            let converted = match subtitle.codec {
                "subrip" => webvtt::srt_to_webvtt(&raw),
                "webvtt" => webvtt::normalize_webvtt(&raw),
                _ => return Err(not_found()),
            };
            return Ok(SubtitlePayload::Bytes {
                body: converted.into_bytes(),
                content_type: format.content_type(),
            });
        }
        if format.extension() != sidecar_extension(subtitle.codec) {
            return Err(not_found());
        }
        match &subtitle.input {
            SourceInput::File(path) => Ok(SubtitlePayload::File {
                path: path.clone(),
                content_type: format.content_type(),
            }),
            SourceInput::Url(_) => {
                let body = read_raw_subtitle(&self.http, &subtitle.input).await?;
                Ok(SubtitlePayload::Bytes {
                    body,
                    content_type: format.content_type(),
                })
            }
        }
    }

    pub async fn segments(&self, title_id: &str, session_id: Option<&str>) -> AppResult<SkipSegmentsResponse> {
        let media = {
            let sessions = self.lock_sessions();
            session_id
                .and_then(|id| sessions.get(id))
                .or_else(|| {
                    sessions
                        .values()
                        .filter(|session| session.title_id == title_id)
                        .min_by_key(|session| session.idle_for())
                })
                .map(|session| self.media.get_cached(&session.source).unwrap_or_else(|| session.media.clone()))
        };
        let (chapters, duration) = match media.as_deref() {
            Some(media) => (media.chapters.as_slice(), media.duration),
            None => (&[][..], None),
        };
        self.segments.for_title(title_id, chapters, duration).await
    }

    pub async fn external_subtitles_list(&self, viewer: &Viewer, title_id: &str) -> AppResult<RemoteSubtitlesResponse> {
        let mut response = self.opensubtitles.list(title_id).await?;
        let token = self.tokens.mint(viewer.profile, EXTERNAL_SUBTITLE_FETCH_PATH);
        for subtitle in &mut response.subtitles {
            subtitle.url = tokenized_external_fetch_url(&subtitle.url, &token);
        }
        Ok(response)
    }

    pub async fn fetch_external_subtitle(&self, url: &str) -> AppResult<String> {
        self.opensubtitles.fetch_webvtt(url).await
    }

    async fn shutdown(&self) {
        let sessions: Vec<_> = self.lock_sessions().drain().map(|(_, session)| session).collect();
        for job in sessions.iter().filter_map(|session| session.job.as_ref()) {
            job.pause();
        }
        drop(sessions);
        remove_directory_with_retries(&self.sessions_dir, &DISCARD_RETRY_DELAYS[..3]).await;
    }

    fn session(&self, id: &str) -> AppResult<Arc<Session>> {
        let session = self.lock_sessions().get(id).cloned().ok_or_else(not_found)?;
        session.touch();
        Ok(session)
    }

    fn lock_sessions(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn discard(&self, session: Arc<Session>) {
        if let Some(job) = &session.job {
            job.pause();
        }
        let directory = self.sessions_dir.join(&session.id);
        self.background.spawn(async move {
            drop(session);
            remove_directory_with_retries(&directory, &DISCARD_RETRY_DELAYS).await;
        });
    }

    fn sweep_once(&self) {
        let sessions: Vec<_> = self.lock_sessions().values().cloned().collect();
        for session in sessions {
            if session.idle_for() > SESSION_IDLE {
                if let Some(session) = self.lock_sessions().remove(&session.id) {
                    self.discard(session);
                }
            } else if let Some(job) = &session.job
                && job.idle_for() > JOB_IDLE
            {
                job.pause();
            }
        }
        let sweeps = self.sweep_count.fetch_add(1, Ordering::Relaxed) + 1;
        if sweeps.is_multiple_of(SUBTITLE_CLEANUP_SWEEPS) {
            self.subtitles.cleanup();
        }
    }
}

fn is_simple_uuid(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_stale_sessions_dir(name: &str) -> bool {
    name.strip_prefix(STALE_SESSIONS_PREFIX).is_some_and(is_simple_uuid)
}

fn is_real_dir_type(file_type: std::fs::FileType) -> bool {
    !file_type.is_symlink() && file_type.is_dir()
}

fn is_real_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| is_real_dir_type(metadata.file_type()))
}

async fn is_real_directory_async(path: &Path) -> bool {
    tokio::fs::symlink_metadata(path)
        .await
        .is_ok_and(|metadata| is_real_dir_type(metadata.file_type()))
}

fn owned_session_dirs(sessions_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(sessions_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(is_simple_uuid)
                && entry.file_type().is_ok_and(is_real_dir_type)
        })
        .map(|entry| entry.path())
        .collect()
}

fn detach_stale_sessions(work_dir: &Path, sessions_dir: &Path) -> Vec<PathBuf> {
    if !is_real_directory(sessions_dir) {
        return Vec::new();
    }
    let stale_dir = work_dir.join(format!("{STALE_SESSIONS_PREFIX}{}", uuid::Uuid::new_v4().simple()));
    match std::fs::rename(sessions_dir, &stale_dir) {
        Ok(()) => Vec::new(),
        Err(error) => {
            tracing::warn!(%error, path = %sessions_dir.display(), "could not move previous playback sessions aside");
            owned_session_dirs(sessions_dir)
        }
    }
}

async fn cleanup_stale_sessions(work_dir: &Path, fallback_entries: Vec<PathBuf>) {
    if let Ok(mut entries) = tokio::fs::read_dir(work_dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_name().to_str().is_some_and(is_stale_sessions_dir)
                && entry.file_type().await.is_ok_and(is_real_dir_type)
            {
                remove_stale_container(&entry.path(), &DISCARD_RETRY_DELAYS[..3]).await;
            }
        }
    }
    for path in fallback_entries {
        remove_owned_directory(&path, &DISCARD_RETRY_DELAYS[..3]).await;
    }
}

async fn remove_stale_container(stale_dir: &Path, delays: &[Duration]) {
    if !is_real_directory_async(stale_dir).await {
        return;
    }
    if let Ok(mut entries) = tokio::fs::read_dir(stale_dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_name().to_str().is_some_and(is_simple_uuid)
                && entry.file_type().await.is_ok_and(is_real_dir_type)
            {
                remove_owned_directory(&entry.path(), delays).await;
            }
        }
    }
    let _ = tokio::fs::remove_dir(stale_dir).await;
}

async fn remove_owned_directory(directory: &Path, delays: &[Duration]) {
    if !is_real_directory_async(directory).await {
        return;
    }
    remove_directory_with_retries(directory, delays).await;
}

async fn remove_directory_with_retries(directory: &Path, delays: &[Duration]) {
    if !directory.exists() || tokio::fs::remove_dir_all(directory).await.is_ok() {
        return;
    }
    for delay in delays {
        tokio::time::sleep(*delay).await;
        if !directory.exists() || tokio::fs::remove_dir_all(directory).await.is_ok() {
            return;
        }
    }
}

async fn sweep(playback: Weak<Playback>, stopping: impl Future<Output = ()>) {
    let mut interval = tokio::time::interval(SWEEP_EVERY);
    tokio::pin!(stopping);
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = &mut stopping => break,
        }
        let Some(playback) = playback.upgrade() else { return };
        playback.sweep_once();
    }
    if let Some(playback) = playback.upgrade() {
        playback.shutdown().await;
    }
}

fn not_found() -> AppError {
    AppError::not_found("No such playback session.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ClientProfile;
    use crate::probe::{AudioStream, Transfer, VideoStream};
    use crate::source::{FilesFuture, SourceFile, SourceFuture};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("watchit-playback-{label}-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct EmptyResolver;

    impl SourceResolver for EmptyResolver {
        fn resolve(&self, _viewer: &Viewer, _source: &SourceRef) -> SourceFuture<'_> {
            Box::pin(async { Err(AppError::not_found("missing")) })
        }

        fn files(&self, _info_hash: &str) -> FilesFuture<'_> {
            Box::pin(async { Ok(Vec::<SourceFile>::new()) })
        }
    }

    #[tokio::test]
    async fn startup_cleanup_removes_owned_stale_sessions_without_touching_active_or_unowned() {
        let data = TempDir::new("startup-cleanup");
        let playback_dir = data.0.join("playback");
        let old_id = uuid::Uuid::new_v4().simple().to_string();
        let older_id = uuid::Uuid::new_v4().simple().to_string();
        let prior_stale_id = uuid::Uuid::new_v4().simple().to_string();
        let stale_session = playback_dir.join("sessions").join(&old_id);
        let prior_stale_root = playback_dir.join(format!("{STALE_SESSIONS_PREFIX}{prior_stale_id}"));
        let prior_stale = prior_stale_root.join(&older_id);
        let unowned_stale = playback_dir.join("sessions-stale-custom");
        let subtitles_dir = playback_dir.join("subtitles");
        std::fs::create_dir_all(&stale_session).unwrap();
        std::fs::create_dir_all(&prior_stale).unwrap();
        std::fs::create_dir_all(&unowned_stale).unwrap();
        std::fs::create_dir_all(&subtitles_dir).unwrap();
        std::fs::write(stale_session.join("seg00000.m4s"), b"old").unwrap();
        std::fs::write(prior_stale.join("seg00000.m4s"), b"older").unwrap();
        let unowned_file = unowned_stale.join("keep.txt");
        std::fs::write(&unowned_file, b"keep").unwrap();
        let orphan_sub = subtitles_dir.join("orphan-0-0.vtt.part");
        std::fs::write(&orphan_sub, b"part").unwrap();

        let context = Context::open(data.0.clone()).unwrap();
        let playback = Playback::open(&context, Arc::new(EmptyResolver), &data.0.join("missing-ffmpeg")).unwrap();

        let active_id = uuid::Uuid::new_v4().simple().to_string();
        let active_file = playback_dir.join("sessions").join(&active_id).join("seg00000.m4s");
        std::fs::create_dir_all(active_file.parent().unwrap()).unwrap();
        std::fs::write(&active_file, b"live").unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let stale_left = std::fs::read_dir(&playback_dir)
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_str().is_some_and(is_stale_sessions_dir));
            if !stale_left && !orphan_sub.exists() {
                break;
            }
            assert!(tokio::time::Instant::now() < deadline, "background startup cleanup did not finish");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert!(active_file.exists());
        assert!(unowned_file.exists());
        assert!(!stale_session.exists());
        assert!(!prior_stale_root.exists());
        assert!(!orphan_sub.exists());

        drop(playback);
        context.background.stop();
        context.background.finished().await;
    }

    #[test]
    fn owned_session_dirs_ignores_non_uuid_files_and_links() {
        let dir = TempDir::new("owned-dirs");
        let target_dir = TempDir::new("linked-target");
        let target_file = target_dir.0.join("precious.txt");
        std::fs::write(&target_file, b"keep").unwrap();

        let uuid_dir = dir.0.join(uuid::Uuid::new_v4().simple().to_string());
        let non_uuid_dir = dir.0.join("custom-folder");
        let uuid_file = dir.0.join(uuid::Uuid::new_v4().simple().to_string());
        let linked_uuid = dir.0.join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir_all(&uuid_dir).unwrap();
        std::fs::create_dir_all(&non_uuid_dir).unwrap();
        std::fs::write(&uuid_file, b"not-a-dir").unwrap();

        #[cfg(windows)]
        let linked_ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&linked_uuid)
            .arg(&target_dir.0)
            .output()
            .is_ok_and(|out| out.status.success());
        #[cfg(unix)]
        let linked_ok = std::os::unix::fs::symlink(&target_dir.0, &linked_uuid).is_ok();

        let found = owned_session_dirs(&dir.0);
        assert_eq!(found, vec![uuid_dir]);
        if linked_ok {
            assert!(target_file.exists());
        }
    }

    #[tokio::test]
    async fn remove_stale_container_skips_linked_and_non_uuid_children() {
        let work = TempDir::new("stale-container");
        let target_dir = TempDir::new("stale-link-target");
        let target_file = target_dir.0.join("precious.txt");
        std::fs::write(&target_file, b"keep").unwrap();

        let stale_root = work.0.join(format!("{STALE_SESSIONS_PREFIX}{}", uuid::Uuid::new_v4().simple()));
        let owned_child = stale_root.join(uuid::Uuid::new_v4().simple().to_string());
        let linked_child = stale_root.join(uuid::Uuid::new_v4().simple().to_string());
        let custom_child = stale_root.join("not-a-uuid");
        std::fs::create_dir_all(&owned_child).unwrap();
        std::fs::create_dir_all(&custom_child).unwrap();
        std::fs::write(owned_child.join("seg00000.m4s"), b"stale").unwrap();
        std::fs::write(custom_child.join("keep.txt"), b"keep").unwrap();

        #[cfg(windows)]
        let linked_ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&linked_child)
            .arg(&target_dir.0)
            .output()
            .is_ok_and(|out| out.status.success());
        #[cfg(unix)]
        let linked_ok = std::os::unix::fs::symlink(&target_dir.0, &linked_child).is_ok();

        remove_stale_container(&stale_root, &[Duration::from_millis(1)]).await;

        assert!(!owned_child.exists());
        assert!(custom_child.join("keep.txt").exists());
        if linked_ok {
            assert!(target_file.exists());
            let _ = std::fs::remove_dir(&linked_child);
        }
    }

    #[tokio::test]
    async fn decide_session_skips_encoder_detection_for_direct_and_remux() {
        let data = TempDir::new("decide-encoders");
        let context = Context::open(data.0.clone()).unwrap();
        let playback = Playback::open(&context, Arc::new(EmptyResolver), &data.0.join("missing-ffmpeg")).unwrap();
        let client = ClientProfile {
            player: Player::Browser,
            containers: vec!["mp4".into()],
            video_codecs: vec!["h264".into()],
            audio_codecs: vec!["aac".into()],
            hdr: false,
            max_height: 1080,
        };
        let request = CreateSession {
            title_id: "tt0000001".into(),
            source: SourceRef {
                info_hash: "0123456789abcdef".into(),
                file_index: 0,
            },
            client,
            start_seconds: None,
            audio_track: None,
            subtitle_track: None,
        };
        let media = Media {
            formats: vec!["matroska".into()],
            start: 0.0,
            duration: Some(120.0),
            video: Some(VideoStream {
                index: 0,
                codec: "h264".into(),
                pixel_format: "yuv420p".into(),
                bit_depth: 8,
                width: 1920,
                height: 1080,
                frame_rate: Some(24.0),
                transfer: Transfer::Sdr,
                dolby_vision: None,
            }),
            audio: vec![AudioStream {
                index: 1,
                codec: "aac".into(),
                channels: 2,
                language: Some("en".into()),
                title: None,
                default: true,
            }],
            subtitles: Vec::new(),
            chapters: Vec::new(),
        };

        let (decision, _) = playback.decide_session(&media, &request).await.unwrap();
        assert_eq!(decision.mode, Mode::Remux);
        assert!(playback.encoders.get().is_none());

        let mut transcode_request = request;
        transcode_request.client.max_height = 480;
        let (transcode_decision, _) = playback.decide_session(&media, &transcode_request).await.unwrap();
        assert_eq!(transcode_decision.mode, Mode::Transcode);
        assert!(playback.encoders.get().is_some());

        drop(playback);
        context.background.stop();
        context.background.finished().await;
    }

    struct SidecarResolver {
        files: Vec<(SourceFile, PathBuf)>,
    }

    impl SourceResolver for SidecarResolver {
        fn resolve(&self, _viewer: &Viewer, source: &SourceRef) -> SourceFuture<'_> {
            let found = self
                .files
                .iter()
                .find(|(file, _)| file.index == source.file_index)
                .map(|(_, path)| SourceInput::File(path.clone()));
            Box::pin(async move { found.ok_or_else(|| AppError::not_found("missing")) })
        }

        fn files(&self, _info_hash: &str) -> FilesFuture<'_> {
            let list: Vec<SourceFile> = self.files.iter().map(|(file, _)| file.clone()).collect();
            Box::pin(async move { Ok(list) })
        }
    }

    #[tokio::test]
    async fn direct_session_without_ffmpeg_serves_sidecar_subtitles_over_tokenized_http_urls() {
        let data = TempDir::new("sidecar-no-ffmpeg");
        let media_dir = data.0.join("media");
        std::fs::create_dir_all(&media_dir).unwrap();
        let video_path = media_dir.join("Movie.2024.mkv");
        let srt_path = media_dir.join("Movie.2024.eng.srt");
        let ass_path = media_dir.join("Movie.2024.jpn.ass");
        std::fs::write(&video_path, b"video").unwrap();
        std::fs::write(&srt_path, b"1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
        std::fs::write(&ass_path, b"[Script Info]\nTitle: Test\n").unwrap();

        let resolver = SidecarResolver {
            files: vec![
                (SourceFile { index: 0, path: "Movie.2024.mkv".into() }, video_path),
                (SourceFile { index: 1, path: "Movie.2024.eng.srt".into() }, srt_path.clone()),
                (SourceFile { index: 2, path: "Movie.2024.jpn.ass".into() }, ass_path.clone()),
            ],
        };
        let context = Context::open(data.0.clone()).unwrap();
        let playback = Playback::open(&context, Arc::new(resolver), &data.0.join("missing-ffmpeg")).unwrap();
        let viewer = Viewer { profile: 7, admin: false, region: None };
        let session = playback
            .create(
                &viewer,
                CreateSession {
                    title_id: "tt1234567".into(),
                    source: SourceRef {
                        info_hash: "abcdef0123456789".into(),
                        file_index: 0,
                    },
                    client: ClientProfile {
                        player: Player::Browser,
                        containers: vec!["mkv".into()],
                        video_codecs: vec!["h264".into()],
                        audio_codecs: vec!["aac".into()],
                        hdr: false,
                        max_height: 1080,
                    },
                    start_seconds: None,
                    audio_track: None,
                    subtitle_track: None,
                },
            )
            .await
            .unwrap();

        assert_eq!(session.subtitle_tracks.len(), 2);
        let srt_track = session.subtitle_tracks.iter().find(|t| t.codec == "subrip").unwrap();
        let ass_track = session.subtitle_tracks.iter().find(|t| t.codec == "ass").unwrap();

        for (track, expected_ext) in [(srt_track, ".srt"), (ass_track, ".ass")] {
            assert!(track.external);
            let url = track.url.as_deref().unwrap();
            assert!(url.starts_with(&format!("/api/playback/sessions/{}/subtitles/", session.id)));
            let parsed = reqwest::Url::parse(&format!("http://localhost{url}")).unwrap();
            assert!(parsed.path().ends_with(expected_ext));
            let token = parsed
                .query_pairs()
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.into_owned())
                .unwrap();
            assert_eq!(context.tokens.verify(&token, parsed.path()), Some(viewer.profile));
        }

        let srt_payload = playback.subtitle(&session.id, srt_track.index, SubtitleFormat::Srt).await.unwrap();
        assert!(matches!(srt_payload, SubtitlePayload::File { path, content_type } if path == srt_path && content_type.starts_with("application/x-subrip")));

        let ass_payload = playback.subtitle(&session.id, ass_track.index, SubtitleFormat::Ass).await.unwrap();
        assert!(matches!(ass_payload, SubtitlePayload::File { path, content_type } if path == ass_path && content_type.starts_with("text/x-ssa")));

        let vtt_payload = playback.subtitle(&session.id, srt_track.index, SubtitleFormat::Vtt).await.unwrap();
        let SubtitlePayload::File { path: vtt_path, .. } = vtt_payload else {
            panic!("expected converted webvtt file");
        };
        let vtt_text = std::fs::read_to_string(vtt_path).unwrap();
        assert!(vtt_text.starts_with("WEBVTT"));
        assert!(vtt_text.contains("00:00:01.000 --> 00:00:02.000"));

        drop(playback);
        context.background.stop();
        context.background.finished().await;
    }

    #[test]
    fn external_subtitle_fetch_url_token_authenticates_fetch_path() {
        let data = TempDir::new("external-sub-token");
        let context = Context::open(data.0.clone()).unwrap();
        let token = context.tokens.mint(42, EXTERNAL_SUBTITLE_FETCH_PATH);
        let raw_url = "https://subs5.strem.io/en/download/subencoding-utf8/src-api/file/123?a=1&b=2";
        let signed = tokenized_external_fetch_url(raw_url, &token);

        let parsed = reqwest::Url::parse(&format!("http://localhost{signed}")).unwrap();
        assert_eq!(parsed.path(), EXTERNAL_SUBTITLE_FETCH_PATH);
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
        assert_eq!(params.get("url").map(String::as_str), Some(raw_url));
        let signed_token = params.get("token").unwrap();
        assert_eq!(context.tokens.verify(signed_token, parsed.path()), Some(42));
        assert_eq!(context.tokens.verify(signed_token, "/api/library"), None);
    }
}
