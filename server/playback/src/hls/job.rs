use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use tokio::sync::{Notify, OnceCell, oneshot};
use watchit_core::{AppError, AppResult, Background};

use super::fragments::read_init;
use super::recipe::Recipe;
use super::run::{RunEvent, RunExit, spawn};
use super::segments::{SEGMENT_SECONDS, Segment};
use crate::ffmpeg::Tools;

const RESTART_GAP: usize = (24.0 / SEGMENT_SECONDS) as usize;
const THROTTLE_SEGMENTS: usize = (180.0 / SEGMENT_SECONDS) as usize;
const KEEP_SEGMENTS: usize = (720.0 / SEGMENT_SECONDS) as usize;
const MAX_STARTS_PER_REQUEST: u32 = 2;

pub struct Job {
    inner: Arc<Inner>,
    init: OnceCell<Vec<u8>>,
}

struct Inner {
    segments: Vec<Segment>,
    tools: Tools,
    background: Background,
    directory: PathBuf,
    state: Mutex<State>,
    changed: Notify,
}

struct State {
    recipe: Recipe,
    ready: BTreeMap<usize, PathBuf>,
    run: Option<Run>,
    runs: u64,
    last_request: usize,
    last_access: Instant,
    waiting: usize,
    terminal_failure: bool,
}

enum SegmentAction {
    Ready(PathBuf),
    Wait(u64),
    Start { fallback: bool },
    Superseded,
    Failed,
}

struct Run {
    id: u64,
    first: usize,
    end: usize,
    latest: Option<usize>,
    exit: Option<RunExit>,
    stop: Option<oneshot::Sender<()>>,
}

impl Run {
    fn covers(&self, index: usize) -> bool {
        let current = self.latest.map_or(self.first, |latest| latest + 1);
        self.exit.is_none() && index >= self.first && index < self.end && index <= current + RESTART_GAP
    }

    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

impl Job {
    pub fn start(recipe: Recipe, tools: Tools, background: Background, directory: PathBuf, first: usize) -> AppResult<Self> {
        let segments = recipe.segments.clone();
        let state = State {
            recipe,
            ready: BTreeMap::new(),
            run: None,
            runs: 0,
            last_request: first,
            last_access: Instant::now(),
            waiting: 0,
            terminal_failure: false,
        };
        let inner = Arc::new(Inner {
            segments,
            tools,
            background,
            directory,
            state: Mutex::new(state),
            changed: Notify::new(),
        });
        inner.start_run(&mut inner.lock(), first)?;
        Ok(Self {
            inner,
            init: OnceCell::new(),
        })
    }

    pub fn segments(&self) -> &[Segment] {
        &self.inner.segments
    }

    pub async fn init(&self) -> AppResult<&[u8]> {
        let init = self
            .init
            .get_or_try_init(|| async {
                let current = self.inner.lock().last_request;
                let path = self.segment(current).await?;
                read_init(&path).await.map_err(AppError::internal)
            })
            .await?;
        Ok(init)
    }

    pub async fn segment(&self, index: usize) -> AppResult<PathBuf> {
        let _waiting = Waiting::enter(&self.inner);
        let mut starts = 0;
        let mut watching_run = None;
        loop {
            let changed = self.inner.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let init_locked = self.init.initialized();
            {
                let mut state = self.inner.lock();
                match next_action(&state, index, watching_run, starts, init_locked) {
                    SegmentAction::Ready(path) => {
                        state.last_request = index;
                        state.last_access = Instant::now();
                        return Ok(path);
                    }
                    SegmentAction::Wait(run_id) => {
                        state.last_request = index;
                        state.last_access = Instant::now();
                        watching_run = Some(run_id);
                    }
                    SegmentAction::Start { fallback } => {
                        state.last_request = index;
                        state.last_access = Instant::now();
                        if fallback && let Some(software) = state.recipe.software_fallback() {
                            tracing::warn!("hardware video encode failed, falling back to software");
                            state.recipe = software;
                        }
                        starts += 1;
                        self.inner.start_run(&mut state, index)?;
                        watching_run = state.run.as_ref().map(|run| run.id);
                    }
                    SegmentAction::Superseded => {
                        return Err(AppError::new(
                            StatusCode::CONFLICT,
                            format!("Seek superseded segment {index}."),
                        ));
                    }
                    SegmentAction::Failed => {
                        return Err(failure(&state, index));
                    }
                }
            }
            changed.await;
        }
    }

    pub fn idle_for(&self) -> Duration {
        let state = self.inner.lock();
        if state.waiting > 0 {
            Duration::ZERO
        } else {
            state.last_access.elapsed()
        }
    }

    pub fn pause(&self) {
        if let Some(run) = self.inner.lock().run.as_mut() {
            run.stop();
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.pause();
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn start_run(self: &Arc<Self>, state: &mut State, first: usize) -> AppResult<()> {
        if let Some(previous) = state.run.as_mut() {
            previous.stop();
        }
        state.runs += 1;
        let id = state.runs;
        let end = state.recipe.run_end(first);
        let args = state.recipe.arguments(first, end);
        let (stop, stopped) = oneshot::channel();
        let directory = self.directory.join(format!("run-{id}"));
        let run_dir = directory.clone();
        let weak = Arc::downgrade(self);
        spawn(
            &self.tools,
            &self.background,
            &directory,
            &args,
            stopped,
            move |event| on_event(&weak, id, &run_dir, event),
        )
        .map_err(AppError::internal)?;
        state.run = Some(Run {
            id,
            first,
            end,
            latest: None,
            exit: None,
            stop: Some(stop),
        });
        Ok(())
    }
}

fn next_action(
    state: &State,
    index: usize,
    watching_run: Option<u64>,
    starts: u32,
    init_locked: bool,
) -> SegmentAction {
    if let Some(path) = state.ready.get(&index) {
        return SegmentAction::Ready(path.clone());
    }
    if state.terminal_failure {
        return SegmentAction::Failed;
    }
    if let Some(run) = &state.run
        && run.covers(index)
    {
        return SegmentAction::Wait(run.id);
    }
    if let (Some(watched), Some(run)) = (watching_run, &state.run)
        && run.id != watched
        && run.exit.is_none()
    {
        return SegmentAction::Superseded;
    }
    if starts >= MAX_STARTS_PER_REQUEST {
        return SegmentAction::Failed;
    }
    let failed_without_output = state
        .run
        .as_ref()
        .is_some_and(|run| matches!(run.exit, Some(RunExit::Failed(_))) && run.latest.is_none());
    if failed_without_output && state.recipe.software_fallback().is_none() {
        return SegmentAction::Failed;
    }
    let can_fallback = failed_without_output
        && state.recipe.software_fallback().is_some()
        && (!init_locked || !state.recipe.changes_codec_on_fallback());
    SegmentAction::Start { fallback: can_fallback }
}

fn on_event(inner: &Weak<Inner>, id: u64, run_dir: &Path, event: RunEvent) {
    let Some(inner) = inner.upgrade() else { return };
    let mut ready_snapshot = None;
    {
        let mut state = inner.lock();
        let throttle_after = state.last_request + THROTTLE_SEGMENTS;
        let current = state.run.as_mut().filter(|run| run.id == id);
        match event {
            RunEvent::Segment(index, path) => {
                if let Some(run) = current {
                    run.latest = Some(index);
                    if index > throttle_after {
                        run.stop();
                    }
                }
                if let Some(previous) = state.ready.insert(index, path.clone())
                    && previous != path
                {
                    remove_segment_file(&previous);
                }
                discard_distant(&mut state);
            }
            RunEvent::Exit(exit) => {
                if let RunExit::Failed(ref stderr) = exit {
                    tracing::warn!(run_id = id, stderr = %stderr.trim(), "hls transcode run failed");
                }
                let software_only = state.recipe.software_fallback().is_none();
                let mut latched = false;
                if let Some(run) = state.run.as_mut().filter(|run| run.id == id) {
                    latched = software_only && run.latest.is_none() && matches!(exit, RunExit::Failed(_));
                    run.exit = Some(exit);
                    run.stop = None;
                }
                if latched {
                    state.terminal_failure = true;
                }
                ready_snapshot = Some(state.ready.values().cloned().collect::<HashSet<_>>());
            }
        }
    }
    if let Some(ready) = ready_snapshot {
        cleanup_run_dir(run_dir, &ready);
    }
    inner.changed.notify_waiters();
}

fn discard_distant(state: &mut State) {
    let kept = state.last_request.saturating_sub(KEEP_SEGMENTS)..=state.last_request + KEEP_SEGMENTS;
    let distant: Vec<usize> = state.ready.keys().copied().filter(|index| !kept.contains(index)).collect();
    for index in distant {
        if let Some(path) = state.ready.remove(&index) {
            remove_segment_file(&path);
        }
    }
}

fn remove_segment_file(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

fn cleanup_run_dir(directory: &Path, ready: &HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !ready.contains(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
    let _ = std::fs::remove_dir(directory);
}

fn failure(state: &State, index: usize) -> AppError {
    if state.terminal_failure || matches!(state.run.as_ref().and_then(|run| run.exit.as_ref()), Some(RunExit::Failed(_))) {
        AppError::internal("Playback transcoding failed.")
    } else {
        AppError::internal(format!("Segment {index} was not produced."))
    }
}

struct Waiting<'a>(&'a Inner);

impl<'a> Waiting<'a> {
    fn enter(inner: &'a Inner) -> Self {
        inner.lock().waiting += 1;
        Self(inner)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.lock().waiting -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Mode;
    use crate::decide::{Decision, VideoPlan, VideoTarget};
    use crate::ffmpeg::Encoders;
    use crate::probe::{Media, Transfer, VideoStream};
    use crate::source::SourceInput;

    fn sample_recipe(keep_hdr: Option<Transfer>, nvenc: bool) -> Recipe {
        let media = Media {
            formats: vec!["matroska".into()],
            start: 0.0,
            duration: Some(1200.0),
            video: Some(VideoStream {
                index: 0,
                codec: "hevc".into(),
                pixel_format: "yuv420p10le".into(),
                bit_depth: 10,
                width: 3840,
                height: 2160,
                frame_rate: Some(24.0),
                transfer: keep_hdr.unwrap_or(Transfer::Sdr),
                dolby_vision: None,
            }),
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
        };
        let decision = Decision {
            mode: Mode::Transcode,
            reasons: Vec::new(),
            video: Some(VideoPlan::Encode(VideoTarget {
                width: 1920,
                height: 1080,
                keep_hdr,
                tonemap: false,
            })),
            audio: None,
            burn_in: None,
        };
        let encoders = Encoders {
            h264_nvenc: nvenc,
            hevc_nvenc: nvenc,
            tonemap_cuda: nvenc,
        };
        Recipe::new(SourceInput::File(PathBuf::from("movie.mkv")), &media, &decision, None, encoders).unwrap()
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("watchit-job-{label}-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cleanup_run_dir_removes_unannounced_partials_and_empty_dirs() {
        let dir = TempDir::new("cleanup");
        let run1 = dir.0.join("run-1");
        let run2 = dir.0.join("run-2");
        std::fs::create_dir_all(&run1).unwrap();
        std::fs::create_dir_all(&run2).unwrap();

        let kept = run1.join("0.mp4");
        let partial1 = run1.join("1.mp4");
        let partial2 = run2.join("5.mp4");
        std::fs::write(&kept, b"ready").unwrap();
        std::fs::write(&partial1, b"partial").unwrap();
        std::fs::write(&partial2, b"partial").unwrap();

        let ready = HashSet::from([kept.clone()]);
        cleanup_run_dir(&run1, &ready);
        cleanup_run_dir(&run2, &ready);

        assert!(kept.exists());
        assert!(!partial1.exists());
        assert!(run1.exists());
        assert!(!partial2.exists());
        assert!(!run2.exists());
    }

    #[test]
    fn discard_distant_evicts_outside_window_and_reaps_empty_run_dir() {
        let dir = TempDir::new("distant");
        let run1 = dir.0.join("run-1");
        std::fs::create_dir_all(&run1).unwrap();
        let old = run1.join("0.mp4");
        std::fs::write(&old, b"old").unwrap();

        let run2 = dir.0.join("run-2");
        std::fs::create_dir_all(&run2).unwrap();
        let near = run2.join("200.mp4");
        std::fs::write(&near, b"near").unwrap();

        let mut state = State {
            recipe: sample_recipe(None, false),
            ready: BTreeMap::from([(0, old.clone()), (200, near.clone())]),
            run: None,
            runs: 2,
            last_request: 200,
            last_access: Instant::now(),
            waiting: 0,
            terminal_failure: false,
        };
        discard_distant(&mut state);

        assert!(!state.ready.contains_key(&0));
        assert!(state.ready.contains_key(&200));
        assert!(!old.exists());
        assert!(!run1.exists());
        assert!(near.exists());
    }

    #[test]
    fn rapid_seek_supersedes_stale_waiter_without_restarting() {
        let state = State {
            recipe: sample_recipe(None, true),
            ready: BTreeMap::new(),
            run: Some(Run {
                id: 2,
                first: 100,
                end: 150,
                latest: None,
                exit: None,
                stop: None,
            }),
            runs: 2,
            last_request: 100,
            last_access: Instant::now(),
            waiting: 1,
            terminal_failure: false,
        };
        assert!(matches!(next_action(&state, 10, Some(1), 1, false), SegmentAction::Superseded));
        assert!(matches!(next_action(&state, 102, Some(2), 1, false), SegmentAction::Wait(2)));
        assert!(matches!(next_action(&state, 180, None, 0, false), SegmentAction::Start { fallback: false }));
    }

    #[test]
    fn hardware_failure_triggers_software_fallback_when_codec_is_compatible() {
        let failed_run = Run {
            id: 1,
            first: 0,
            end: 150,
            latest: None,
            exit: Some(RunExit::Failed("nvenc failed".into())),
            stop: None,
        };
        let state_hdr = State {
            recipe: sample_recipe(Some(Transfer::Pq), true),
            ready: BTreeMap::new(),
            run: Some(failed_run),
            runs: 1,
            last_request: 0,
            last_access: Instant::now(),
            waiting: 1,
            terminal_failure: false,
        };
        assert!(matches!(next_action(&state_hdr, 0, Some(1), 1, false), SegmentAction::Start { fallback: true }));
        assert!(matches!(next_action(&state_hdr, 0, Some(1), 1, true), SegmentAction::Start { fallback: false }));

        let state_sdr = State {
            recipe: sample_recipe(None, true),
            ..state_hdr
        };
        assert!(matches!(next_action(&state_sdr, 0, Some(1), 1, true), SegmentAction::Start { fallback: true }));
    }

    #[test]
    fn software_failure_without_segments_latches_terminal_error_and_hides_stderr() {
        let dir = TempDir::new("terminal-failure");
        let run_dir = dir.0.join("run-1");
        let state = State {
            recipe: sample_recipe(None, false),
            ready: BTreeMap::new(),
            run: Some(Run {
                id: 1,
                first: 0,
                end: 150,
                latest: None,
                exit: None,
                stop: None,
            }),
            runs: 1,
            last_request: 0,
            last_access: Instant::now(),
            waiting: 0,
            terminal_failure: false,
        };
        let inner = Arc::new(Inner {
            segments: state.recipe.segments.clone(),
            tools: Tools::in_dir(&dir.0),
            background: Background::default(),
            directory: dir.0.clone(),
            state: Mutex::new(state),
            changed: Notify::new(),
        });
        let raw_stderr = "[mov,mp4 @ 0x000001a2b3c4] moov atom not found\nInvalid data found when processing input";
        on_event(&Arc::downgrade(&inner), 1, &run_dir, RunEvent::Exit(RunExit::Failed(raw_stderr.to_owned())));

        let locked = inner.lock();
        assert!(locked.terminal_failure);
        assert!(matches!(next_action(&locked, 0, None, 0, false), SegmentAction::Failed));
        assert!(matches!(next_action(&locked, 5, None, 0, false), SegmentAction::Failed));

        let error = failure(&locked, 0);
        assert_eq!(error.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!error.message.contains("0x000001a2b3c4"));
        assert!(!error.message.contains("moov atom"));
    }
}
