use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::Url;

const MIN_SPEED: f32 = 0.25;
const MAX_SPEED: f32 = 4.0;
const DEFAULT_SPEED: f32 = 1.0;

#[cfg(target_os = "android")]
const CONTROLLER_CLASS: &str = "app.watchit.mobile.NativePlayerController";

#[cfg(target_os = "android")]
const STATE_EVENT: &str = "native-player-state";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioTrack {
    pub id: String,
    pub label: String,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<i32>,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SubtitleTrack {
    pub id: String,
    pub label: String,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerState {
    pub active: bool,
    pub playing: bool,
    pub buffering: bool,
    pub ended: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub buffered_ms: i64,
    pub speed: f64,
    pub error: Option<String>,
    pub audio_tracks: Vec<AudioTrack>,
    pub subtitle_tracks: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadPayload {
    pub url: String,
    pub title: String,
    pub subtitle_url: String,
    pub start_position_ms: i64,
    pub headers: HashMap<String, String>,
}

pub fn default_state() -> PlayerState {
    PlayerState {
        active: false,
        playing: false,
        buffering: false,
        ended: false,
        position_ms: 0,
        duration_ms: 0,
        buffered_ms: 0,
        speed: f64::from(DEFAULT_SPEED),
        error: None,
        audio_tracks: Vec::new(),
        subtitle_tracks: Vec::new(),
    }
}

pub fn parse_state(raw: &str) -> Result<PlayerState, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid player state JSON: {err}"))
}

pub fn validate_media_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Media URL is required".into());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "Invalid media URL".to_string())?;
    match parsed.scheme() {
        "http" | "https" | "file" | "content" => Ok(parsed.to_string()),
        scheme => Err(format!("Unsupported media URL scheme: {scheme}")),
    }
}

pub fn validate_speed(speed: f32) -> Result<f32, String> {
    if !speed.is_finite() || !(MIN_SPEED..=MAX_SPEED).contains(&speed) {
        return Err(format!(
            "Playback speed must be between {MIN_SPEED} and {MAX_SPEED}"
        ));
    }
    Ok(speed)
}

pub fn build_load_payload(
    url: &str,
    title: Option<String>,
    subtitle_url: Option<String>,
    start_position_ms: Option<i64>,
    headers: Option<HashMap<String, String>>,
) -> Result<LoadPayload, String> {
    let valid_url = validate_media_url(url)?;
    let valid_subtitle = match subtitle_url.as_deref().map(str::trim) {
        None | Some("") => String::new(),
        Some(raw) => validate_media_url(raw)?,
    };
    Ok(LoadPayload {
        url: valid_url,
        title: title.unwrap_or_default(),
        subtitle_url: valid_subtitle,
        start_position_ms: start_position_ms.unwrap_or(0).max(0),
        headers: headers.unwrap_or_default(),
    })
}

#[cfg(target_os = "android")]
mod platform {
    use jni::objects::{JString, JValue};

    use super::{CONTROLLER_CLASS, LoadPayload, PlayerState, STATE_EVENT, parse_state};
    use crate::android::{app_handle, load_class, with_env};
    use tauri::Emitter;

    pub fn load(payload: &LoadPayload) -> Result<(), String> {
        let json = serde_json::to_string(payload).map_err(|err| err.to_string())?;
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            let arg = env.new_string(&json).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "load",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(context), JValue::Object(&arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn call_void(method: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(class, method, "()V", &[])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn seek(position_ms: i64) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(class, "seek", "(J)V", &[JValue::Long(position_ms.max(0))])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_speed(speed: f32) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(class, "setSpeed", "(F)V", &[JValue::Float(speed)])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_subtitle(track_id: &str, external_url: &str, offset_ms: i64) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            let track_arg = env.new_string(track_id).map_err(|err| err.to_string())?;
            let url_arg = env.new_string(external_url).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "setSubtitle",
                "(Ljava/lang/String;Ljava/lang/String;J)V",
                &[
                    JValue::Object(&track_arg),
                    JValue::Object(&url_arg),
                    JValue::Long(offset_ms),
                ],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_audio(track_id: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            let track_arg = env.new_string(track_id).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "setAudio",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&track_arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn state() -> Result<PlayerState, String> {
        let raw = with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            let obj = env
                .call_static_method(class, "stateJson", "()Ljava/lang/String;", &[])
                .map_err(|err| err.to_string())?
                .l()
                .map_err(|err| err.to_string())?;
            let jstr = JString::from(obj);
            let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
            Ok(String::from(value))
        })?;
        parse_state(&raw)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_watchit_mobile_NativePlayerController_onStateChanged(
        mut env: jni::JNIEnv,
        _class: jni::objects::JClass,
        state_json: JString,
    ) {
        let Ok(raw) = env.get_string(&state_json) else {
            return;
        };
        let raw_str = String::from(raw);
        let Ok(parsed) = parse_state(&raw_str) else {
            return;
        };
        if let Some(app) = app_handle() {
            let _ = app.emit(STATE_EVENT, &parsed);
        }
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::{LoadPayload, PlayerState, default_state};

    pub fn load(_payload: &LoadPayload) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn call_void(_method: &str) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn seek(_position_ms: i64) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_speed(_speed: f32) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_subtitle(
        _track_id: &str,
        _external_url: &str,
        _offset_ms: i64,
    ) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_audio(_track_id: &str) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn state() -> Result<PlayerState, String> {
        Ok(default_state())
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_load(
    url: String,
    title: Option<String>,
    subtitle_url: Option<String>,
    start_position_ms: Option<i64>,
    headers: Option<HashMap<String, String>>,
) -> Result<(), String> {
    let payload = build_load_payload(&url, title, subtitle_url, start_position_ms, headers)?;
    platform::load(&payload)
}

#[tauri::command]
pub fn native_player_play() -> Result<(), String> {
    platform::call_void("play")
}

#[tauri::command]
pub fn native_player_pause() -> Result<(), String> {
    platform::call_void("pause")
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_seek(position_ms: i64) -> Result<(), String> {
    platform::seek(position_ms)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_speed(speed: f32) -> Result<(), String> {
    let valid = validate_speed(speed)?;
    platform::set_speed(valid)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_subtitle(
    track_id: Option<String>,
    external_url: Option<String>,
    offset_ms: Option<i64>,
) -> Result<(), String> {
    let valid_url = match external_url.as_deref().map(str::trim) {
        None | Some("") => String::new(),
        Some(raw) => validate_media_url(raw)?,
    };
    platform::set_subtitle(
        track_id.as_deref().unwrap_or(""),
        &valid_url,
        offset_ms.unwrap_or(0),
    )
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_audio(track_id: String) -> Result<(), String> {
    platform::set_audio(track_id.trim())
}

#[tauri::command]
pub fn native_player_stop() -> Result<(), String> {
    platform::call_void("stop")
}

#[tauri::command]
pub fn native_player_enter_pip() -> Result<(), String> {
    platform::call_void("enterPip")
}

#[tauri::command]
pub fn native_player_state() -> Result<PlayerState, String> {
    platform::state()
}
