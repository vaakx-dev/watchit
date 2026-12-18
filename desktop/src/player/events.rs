use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::{self, JoinHandle};

use libmpv2::events::{Event, PropertyData};
use libmpv2::{EndFileReason, Format, Mpv};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Webview};

use crate::logging;
use crate::media_controls::{MediaControls, PlaybackStatus};
use crate::tray;

use super::display::DisplayMonitor;
use super::power::PowerGuard;

const FLAG_PROPS: &[&str] = &["pause", "mute", "paused-for-cache", "seeking", "eof-reached", "idle-active"];
const DOUBLE_PROPS: &[&str] = &[
    "time-pos",
    "duration",
    "volume",
    "speed",
    "sub-delay",
    "demuxer-cache-time",
    "panscan",
    "video-zoom",
];
const JSON_PROPS: &[&str] = &[
    "video-params",
    "video-target-params",
    "track-list",
    "metadata",
    "demuxer-cache-state",
    "audio-device-list",
];
const TRACK_PROPS: &[&str] = &["aid", "sid"];

struct PlaybackState {
    paused: bool,
    idle: bool,
}

impl PlaybackState {
    fn new() -> Self {
        Self { paused: true, idle: true }
    }

    fn set_paused(&mut self, paused: bool) -> bool {
        if self.paused == paused {
            return false;
        }
        self.paused = paused;
        true
    }

    fn set_idle(&mut self, idle: bool) -> bool {
        if self.idle == idle {
            return false;
        }
        self.idle = idle;
        true
    }

    fn on_file_started(&mut self) -> bool {
        self.set_idle(false)
    }

    fn on_end_file(&mut self, idle_active: bool) -> bool {
        self.set_idle(idle_active)
    }

    fn apply_monitors(&self, power: &PowerGuard, display_monitor: &DisplayMonitor) {
        power.set_paused(self.paused);
        power.set_idle(self.idle);
        display_monitor.set_active(!self.idle);
    }
}

pub fn format_of(prop: &str) -> Format {
    if FLAG_PROPS.contains(&prop) {
        Format::Flag
    } else if DOUBLE_PROPS.contains(&prop) {
        Format::Double
    } else {
        Format::String
    }
}

pub fn spawn(
    client: Mpv,
    observe_rx: Receiver<(String, Format)>,
    webview: Webview,
    app: AppHandle,
    power: Arc<PowerGuard>,
    display_monitor: Arc<DisplayMonitor>,
    shutdown: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        client.disable_deprecated_events().ok();
        let mut observed = HashSet::new();
        let mut web_observed = HashSet::new();
        for core_prop in ["pause", "idle-active"] {
            if client.observe_property(core_prop, Format::Flag, 0).is_ok() {
                observed.insert(core_prop.to_string());
            }
        }
        let mut playback = PlaybackState::new();
        while !shutdown.load(Ordering::Relaxed) {
            for (name, format) in observe_rx.try_iter() {
                web_observed.insert(name.clone());
                if observed.contains(&name) {
                    if let Some(data) = current_value(&client, &name, format) {
                        emit_prop(&webview, &name, data);
                    }
                    continue;
                }
                match client.observe_property(&name, format, 0) {
                    Ok(()) => {
                        observed.insert(name);
                    }
                    Err(error) => logging::log("mpv", format!("cannot observe {name}: {error:?}")),
                }
            }
            let message = match client.wait_event(0.1) {
                Some(Ok(Event::PropertyChange { name, change, .. })) => {
                    if name == "pause" {
                        if let PropertyData::Flag(value) = change
                            && playback.set_paused(value)
                        {
                            apply_playback_state(&app, &power, &display_monitor, &playback);
                        }
                    } else if name == "idle-active"
                        && let PropertyData::Flag(value) = change
                        && playback.set_idle(value)
                    {
                        apply_playback_state(&app, &power, &display_monitor, &playback);
                    }
                    if !web_observed.contains(name) {
                        continue;
                    }
                    json!(["mpv-prop-change", { "name": name, "data": prop_value(name, change) }])
                }
                Some(Ok(Event::StartFile | Event::FileLoaded)) => {
                    if playback.on_file_started() {
                        apply_playback_state(&app, &power, &display_monitor, &playback);
                    }
                    continue;
                }
                Some(Ok(Event::EndFile(reason))) => {
                    let idle_active = client.get_property::<bool>("idle-active").unwrap_or(true);
                    if playback.on_end_file(idle_active) {
                        apply_playback_state(&app, &power, &display_monitor, &playback);
                    }
                    json!(["mpv-event-ended", { "reason": end_reason(reason) }])
                }
                Some(Ok(Event::Shutdown)) => break,
                Some(Err(error)) => {
                    logging::log("mpv", format!("event error: {error:?}"));
                    continue;
                }
                _ => continue,
            };
            webview.emit("mpv", message).ok();
        }
        display_monitor.set_active(false);
        power.reset();
    })
}

fn emit_prop(webview: &Webview, name: &str, data: Value) {
    webview.emit("mpv", json!(["mpv-prop-change", { "name": name, "data": data }])).ok();
}

fn apply_playback_state(app: &AppHandle, power: &PowerGuard, display_monitor: &DisplayMonitor, playback: &PlaybackState) {
    playback.apply_monitors(power, display_monitor);
    sync_playback_state(app, playback.paused, playback.idle);
}

fn sync_playback_state(app: &AppHandle, paused: bool, idle: bool) {
    let status = if idle {
        PlaybackStatus::Stopped
    } else if paused {
        PlaybackStatus::Paused
    } else {
        PlaybackStatus::Playing
    };
    if let Some(controls) = app.try_state::<MediaControls>() {
        controls.set_status(status);
        if idle {
            controls.clear_metadata();
        }
    }
    tray::set_playback_state(app, !paused && !idle, !idle);
}

fn current_value(client: &Mpv, name: &str, format: Format) -> Option<Value> {
    match format {
        Format::Flag => client.get_property::<bool>(name).ok().map(Value::from),
        Format::Double => client.get_property::<f64>(name).ok().map(Value::from),
        _ => client
            .get_property::<String>(name)
            .ok()
            .map(|text| prop_value(name, PropertyData::Str(&text))),
    }
}

fn prop_value(name: &str, data: PropertyData) -> Value {
    match data {
        PropertyData::Flag(value) => json!(value),
        PropertyData::Int64(value) => json!(value),
        PropertyData::Double(value) => json!(value),
        PropertyData::OsdStr(value) => json!(value),
        PropertyData::Str(value) if TRACK_PROPS.contains(&name) => json!(value.parse::<i64>().ok()),
        PropertyData::Str(value) if JSON_PROPS.contains(&name) => serde_json::from_str(value).unwrap_or_else(|_| json!(value)),
        PropertyData::Str(value) => json!(value),
    }
}

fn end_reason(reason: EndFileReason) -> &'static str {
    match reason {
        0 => "eof",
        2 => "stop",
        3 => "quit",
        4 => "error",
        5 => "redirect",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::PlaybackState;

    #[test]
    fn preserves_active_state_across_loadfile_replace_and_reactivates_on_start() {
        let mut state = PlaybackState::new();
        assert!(state.set_paused(false));
        assert!(state.set_idle(false));

        assert!(!state.on_end_file(false));
        assert!(!state.idle);
        assert!(!state.paused);

        assert!(state.on_end_file(true));
        assert!(state.idle);

        assert!(state.on_file_started());
        assert!(!state.idle);
        assert!(!state.paused);
    }
}
