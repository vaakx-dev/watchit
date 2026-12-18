mod audio_device;
pub mod bridge;
pub mod commands;
mod display;
mod events;
mod options;
mod power;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use libmpv2::{Format, Mpv};
use tauri::{AppHandle, Webview};

use crate::logging;

use self::audio_device::AudioMonitor;
use self::display::DisplayMonitor;
use self::power::PowerGuard;

struct LaunchConfig {
    app: AppHandle,
    webview: Webview,
    wid: isize,
}

enum RuntimeState<T> {
    Idle,
    Active(Arc<T>),
    Stopped,
}

struct LifecycleState<T> {
    visible: bool,
    runtime: RuntimeState<T>,
}

struct LazyRuntime<T> {
    state: Mutex<LifecycleState<T>>,
}

impl<T> LazyRuntime<T> {
    fn new(visible: bool) -> Self {
        Self {
            state: Mutex::new(LifecycleState {
                visible,
                runtime: RuntimeState::Idle,
            }),
        }
    }

    fn get(&self) -> Option<Arc<T>> {
        let state = self.state.lock().unwrap();
        match &state.runtime {
            RuntimeState::Active(runtime) => Some(Arc::clone(runtime)),
            RuntimeState::Idle | RuntimeState::Stopped => None,
        }
    }

    fn get_or_init(&self, init: impl FnOnce(bool) -> Result<T, String>) -> Result<Arc<T>, String> {
        let mut state = self.state.lock().unwrap();
        match &state.runtime {
            RuntimeState::Active(runtime) => Ok(Arc::clone(runtime)),
            RuntimeState::Stopped => Err("player is shutting down".into()),
            RuntimeState::Idle => {
                let runtime = Arc::new(init(state.visible)?);
                state.runtime = RuntimeState::Active(Arc::clone(&runtime));
                Ok(runtime)
            }
        }
    }

    fn set_visible(&self, visible: bool) -> Option<Arc<T>> {
        let mut state = self.state.lock().unwrap();
        state.visible = visible;
        match &state.runtime {
            RuntimeState::Active(runtime) => Some(Arc::clone(runtime)),
            RuntimeState::Idle | RuntimeState::Stopped => None,
        }
    }

    fn stop(&self) -> Option<Arc<T>> {
        let mut state = self.state.lock().unwrap();
        match std::mem::replace(&mut state.runtime, RuntimeState::Stopped) {
            RuntimeState::Active(runtime) => Some(runtime),
            RuntimeState::Idle | RuntimeState::Stopped => None,
        }
    }
}

pub(super) struct ActivePlayer {
    pub(super) mpv: Arc<Mpv>,
    pub(super) observe: Mutex<Sender<(String, Format)>>,
    power: Arc<PowerGuard>,
    shutdown: Arc<AtomicBool>,
    event_thread: Mutex<Option<JoinHandle<()>>>,
    display_monitor: Arc<DisplayMonitor>,
    audio_monitor: AudioMonitor,
}

impl ActivePlayer {
    fn start(config: &LaunchConfig, visible: bool) -> Result<Self, String> {
        let mpv = Arc::new(options::create(config.wid)?);
        let client = mpv
            .create_client(None)
            .map_err(|error| format!("cannot create mpv event client: {error:?}"))?;
        let (observe, observe_rx) = channel();
        let power = Arc::new(PowerGuard::new());
        let shutdown = Arc::new(AtomicBool::new(false));
        let display_monitor = Arc::new(DisplayMonitor::spawn(Arc::clone(&mpv), config.wid, visible));
        let event_thread = events::spawn(
            client,
            observe_rx,
            config.webview.clone(),
            config.app.clone(),
            Arc::clone(&power),
            Arc::clone(&display_monitor),
            Arc::clone(&shutdown),
        );
        let audio_monitor = AudioMonitor::spawn(Arc::clone(&mpv), config.webview.clone(), Arc::clone(&shutdown));
        Ok(Self {
            mpv,
            observe: Mutex::new(observe),
            power,
            shutdown,
            event_thread: Mutex::new(Some(event_thread)),
            display_monitor,
            audio_monitor,
        })
    }

    fn set_paused(&self, paused: bool) {
        if let Err(error) = self.mpv.set_property("pause", paused) {
            logging::log("mpv", format!("cannot set pause={paused}: {error:?}"));
        }
    }

    fn toggle_pause(&self) {
        let paused = self.mpv.get_property::<bool>("pause").unwrap_or(true);
        self.set_paused(!paused);
    }

    fn is_active(&self) -> bool {
        !self.mpv.get_property::<bool>("idle-active").unwrap_or(true)
    }

    fn shutdown(&self) {
        if self.shutdown.swap(true, Ordering::Relaxed) {
            return;
        }
        self.power.reset();
        self.audio_monitor.stop();
        self.display_monitor.stop();
        let _ = self.mpv.command("quit", &[]);
        if let Some(handle) = self.event_thread.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

pub struct Player {
    config: LaunchConfig,
    runtime: LazyRuntime<ActivePlayer>,
}

impl Player {
    pub fn new(app: AppHandle, webview: Webview, wid: isize, visible: bool) -> Self {
        Self {
            config: LaunchConfig { app, webview, wid },
            runtime: LazyRuntime::new(visible),
        }
    }

    pub(super) fn ensure_started(&self) -> Result<Arc<ActivePlayer>, String> {
        self.runtime.get_or_init(|visible| ActivePlayer::start(&self.config, visible))
    }

    pub fn pause(&self) {
        self.set_paused(true);
    }

    pub fn set_paused(&self, paused: bool) {
        if let Some(active) = self.runtime.get() {
            active.set_paused(paused);
        }
    }

    pub fn toggle_pause(&self) {
        if let Some(active) = self.runtime.get() {
            active.toggle_pause();
        }
    }

    pub fn is_active(&self) -> bool {
        self.runtime.get().is_some_and(|active| active.is_active())
    }

    pub fn add_subtitle(&self, path: &Path) -> Result<(), String> {
        let text = path.to_string_lossy();
        self.run_command("sub-add", &[text.as_ref(), "select"])
    }

    pub fn set_string_property(&self, prop: &str, value: &str) -> Result<(), String> {
        self.ensure_started()?
            .mpv
            .set_property(prop, value)
            .map_err(|error| error.to_string())
    }

    pub fn set_double_property(&self, prop: &str, value: f64) -> Result<(), String> {
        self.ensure_started()?
            .mpv
            .set_property(prop, value)
            .map_err(|error| error.to_string())
    }

    pub fn run_command(&self, command: &str, args: &[&str]) -> Result<(), String> {
        self.ensure_started()?
            .mpv
            .command(command, args)
            .map_err(|error| error.to_string())
    }

    pub fn notify_window_visible(&self, visible: bool) {
        if let Some(active) = self.runtime.set_visible(visible) {
            active.display_monitor.set_visible(visible);
        }
    }

    pub fn notify_display_change(&self) {
        if let Some(active) = self.runtime.get() {
            active.display_monitor.notify_changed();
        }
    }

    pub fn shutdown(&self) {
        if let Some(active) = self.runtime.stop() {
            active.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::LazyRuntime;

    #[test]
    fn initializes_once_across_concurrent_commands_and_preserves_visibility() {
        let runtime = Arc::new(LazyRuntime::<bool>::new(false));
        assert!(runtime.get().is_none());
        assert!(runtime.set_visible(true).is_none());

        let inits = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let runtime = Arc::clone(&runtime);
            let inits = Arc::clone(&inits);
            handles.push(thread::spawn(move || {
                runtime
                    .get_or_init(|visible| {
                        inits.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(20));
                        Ok(visible)
                    })
                    .unwrap()
            }));
        }

        let instances: Vec<Arc<bool>> = handles.into_iter().map(|handle| handle.join().unwrap()).collect();
        assert_eq!(inits.load(Ordering::SeqCst), 1);
        for instance in &instances {
            assert!(**instance);
            assert!(Arc::ptr_eq(&instances[0], instance));
        }

        let stopped = runtime.stop();
        assert!(stopped.is_some());
        assert!(runtime.stop().is_none());
        assert!(runtime.get().is_none());
        assert!(runtime.get_or_init(|visible| Ok(visible)).is_err());
    }

    #[test]
    fn shutdown_while_idle_never_initializes() {
        let runtime = LazyRuntime::<usize>::new(true);
        assert!(runtime.stop().is_none());
        let inits = AtomicUsize::new(0);
        let result = runtime.get_or_init(|_| {
            inits.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        });
        assert!(result.is_err());
        assert_eq!(inits.load(Ordering::SeqCst), 0);
    }
}
