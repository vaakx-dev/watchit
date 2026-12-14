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
use crate::subtitles::Subtitles;
use crate::urls::{raw_path, session_prefix};

const SWEEP_EVERY: Duration = Duration::from_secs(15);
const JOB_IDLE: Duration = Duration::from_secs(60);
const SESSION_IDLE: Duration = Duration::from_secs(60 * 60);
const MEDIA_CACHE_CAPACITY: usize = 64;
const KEYFRAME_CACHE_CAPACITY: usize = 64;
const SUBTITLE_CLEANUP_SWEEPS: u32 = 40;
const DISCARD_RETRY_DELAYS: [Duration; 6] = [
    Duration::from_millis(100),
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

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
    encoders: Arc<OnceCell<Encoders>>,
    media: Arc<BoundedCache<SourceRef, Arc<Media>>>,
    keyframes: BoundedCache<SourceRef, Option<Vec<f64>>>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    subtitles: Subtitles,
    segments: SkipSegments,
    opensubtitles: OpenSubtitles,
    sweep_count: AtomicU32,
}

impl Playback {
    pub fn open(context: &Context, sources: Arc<dyn SourceResolver>, ffmpeg_dir: &Path) -> AppResult<Arc<Self>> {
        let tools = Tools::in_dir(ffmpeg_dir);
        let work_dir = context.paths.folder("playback")?;
        let sessions_dir = work_dir.join("sessions");
        if sessions_dir.exists()
            && let Err(error) = std::fs::remove_dir_all(&sessions_dir)
        {
            tracing::warn!(%error, path = %sessions_dir.display(), "could not clear previous playback sessions");
        }
        std::fs::create_dir_all(&sessions_dir)?;
        let subtitles = Subtitles::new(tools.clone(), work_dir.join("subtitles"));
        subtitles.cleanup_startup();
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
            encoders: Arc::new(OnceCell::new()),
            media: Arc::new(BoundedCache::new(MEDIA_CACHE_CAPACITY)),
            keyframes: BoundedCache::new(KEYFRAME_CACHE_CAPACITY),
            sessions: Mutex::default(),
            sweep_count: AtomicU32::new(0),
        });
        if playback.tools.available() {
            let (tools, encoders) = (playback.tools.clone(), playback.encoders.clone());
            context.background.spawn(async move {
                encoders.get_or_init(|| detect(&tools)).await;
            });
        }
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
        let (resolved, external, encoders) = tokio::join!(
            self.resolve_and_probe(viewer, &source),
            self.external_subtitles(viewer, &source),
            async { *self.encoders.get_or_init(|| detect(&self.tools)).await },
        );
        let (input, media) = resolved?;
        let decision = decide(&media, &request, encoders)?;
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

    pub async fn subtitle(&self, id: &str, stream: u32) -> AppResult<PathBuf> {
        let session = self.session(id)?;
        if let Some(subtitle) = session.external.iter().find(|subtitle| subtitle.index == stream) {
            return self.subtitles.webvtt(&subtitle.source, &subtitle.input, 0).await;
        }
        let listed = session
            .response
            .subtitle_tracks
            .iter()
            .any(|track| track.index == stream && track.url.is_some());
        if !listed {
            return Err(not_found());
        }
        self.subtitles.webvtt(&session.source, &session.input, stream).await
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

    pub async fn external_subtitles_list(&self, title_id: &str) -> AppResult<RemoteSubtitlesResponse> {
        self.opensubtitles.list(title_id).await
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
