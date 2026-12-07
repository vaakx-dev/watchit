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

pub struct Player {
    mpv: Arc<Mpv>,
    observe: Mutex<Sender<(String, Format)>>,
    power: Arc<PowerGuard>,
    shutdown: Arc<AtomicBool>,
    event_thread: Mutex<Option<JoinHandle<()>>>,
    display_monitor: DisplayMonitor,
    audio_monitor: AudioMonitor,
}

impl Player {
    pub fn start(app: AppHandle, webview: Webview, wid: isize, visible: bool) -> Self {
        let mpv = Arc::new(options::create(wid));
        let client = mpv.create_client(None).expect("cannot create mpv event client");
        let (observe, observe_rx) = channel();
        let power = Arc::new(PowerGuard::new());
        let shutdown = Arc::new(AtomicBool::new(false));
        let event_thread = events::spawn(
            client,
            observe_rx,
            webview.clone(),
            app,
            Arc::clone(&power),
            Arc::clone(&shutdown),
        );
        let display_monitor = DisplayMonitor::spawn(Arc::clone(&mpv), wid, visible);
        let audio_monitor = AudioMonitor::spawn(Arc::clone(&mpv), webview, Arc::clone(&shutdown));
        Self {
            mpv,
            observe: Mutex::new(observe),
            power,
            shutdown,
            event_thread: Mutex::new(Some(event_thread)),
            display_monitor,
            audio_monitor,
        }
    }

    pub fn pause(&self) {
        self.set_paused(true);
    }

    pub fn set_paused(&self, paused: bool) {
        if let Err(error) = self.mpv.set_property("pause", paused) {
            logging::log("mpv", format!("cannot set pause={paused}: {error:?}"));
        }
    }

    pub fn toggle_pause(&self) {
        let paused = self.mpv.get_property::<bool>("pause").unwrap_or(true);
        self.set_paused(!paused);
    }

    pub fn is_active(&self) -> bool {
        !self.mpv.get_property::<bool>("idle-active").unwrap_or(true)
    }

    pub fn add_subtitle(&self, path: &Path) -> Result<(), String> {
        let text = path.to_string_lossy();
        self.run_command("sub-add", &[text.as_ref(), "select"])
    }

    pub fn set_string_property(&self, prop: &str, value: &str) -> Result<(), String> {
        self.mpv.set_property(prop, value).map_err(|error| error.to_string())
    }

    pub fn set_double_property(&self, prop: &str, value: f64) -> Result<(), String> {
        self.mpv.set_property(prop, value).map_err(|error| error.to_string())
    }

    pub fn run_command(&self, command: &str, args: &[&str]) -> Result<(), String> {
        self.mpv.command(command, args).map_err(|error| error.to_string())
    }

    pub fn notify_window_visible(&self, visible: bool) {
        self.display_monitor.set_visible(visible);
    }

    pub fn notify_display_change(&self) {
        self.display_monitor.notify_changed();
    }

    pub fn shutdown(&self) {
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
