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

use super::power::PowerGuard;

const FLAG_PROPS: &[&str] = &["pause", "mute", "paused-for-cache", "seeking", "eof-reached", "idle-active"];
const DOUBLE_PROPS: &[&str] = &["time-pos", "duration", "volume", "speed", "demuxer-cache-time", "panscan", "video-zoom"];
const JSON_PROPS: &[&str] = &[
    "video-params",
    "video-target-params",
    "track-list",
    "metadata",
    "demuxer-cache-state",
    "audio-device-list",
];
const TRACK_PROPS: &[&str] = &["aid", "sid"];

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
        let mut paused = true;
        let mut idle = true;
        while !shutdown.load(Ordering::Relaxed) {
            for (name, format) in observe_rx.try_iter() {
                web_observed.insert(name.clone());
                if observed.insert(name.clone()) {
                    if let Err(error) = client.observe_property(&name, format, 0) {
                        logging::log("mpv", format!("cannot observe {name}: {error:?}"));
                    }
                } else if name == "pause" {
                    emit_prop(&webview, "pause", json!(paused));
                } else if name == "idle-active" {
                    emit_prop(&webview, "idle-active", json!(idle));
                }
            }
            let message = match client.wait_event(0.1) {
                Some(Ok(Event::PropertyChange { name, change, .. })) => {
                    if name == "pause" {
                        if let PropertyData::Flag(value) = change {
                            paused = value;
                            power.set_paused(paused);
                            sync_playback_state(&app, paused, idle);
                        }
                    } else if name == "idle-active"
                        && let PropertyData::Flag(value) = change
                    {
                        idle = value;
                        power.set_idle(idle);
                        sync_playback_state(&app, paused, idle);
                    }
                    if !web_observed.contains(name) {
                        continue;
                    }
                    json!(["mpv-prop-change", { "name": name, "data": prop_value(name, change) }])
                }
                Some(Ok(Event::EndFile(reason))) => {
                    power.set_idle(true);
                    sync_playback_state(&app, true, true);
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
        power.reset();
    })
}

fn emit_prop(webview: &Webview, name: &str, data: Value) {
    webview.emit("mpv", json!(["mpv-prop-change", { "name": name, "data": data }])).ok();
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
