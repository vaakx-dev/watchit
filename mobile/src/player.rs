use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::Url;

const MIN_SPEED: f32 = 0.25;
const MAX_SPEED: f32 = 4.0;
const DEFAULT_SPEED: f32 = 1.0;
const MIN_FONT_SCALE: f32 = 0.5;
const MAX_FONT_SCALE: f32 = 2.5;
const MAX_BOTTOM_PADDING: f32 = 0.4;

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
    #[serde(default)]
    pub subtitle_offset_ms: i64,
    #[serde(default = "default_resize_mode")]
    pub resize_mode: String,
    pub error: Option<String>,
    pub audio_tracks: Vec<AudioTrack>,
    pub subtitle_tracks: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerStateUpdate {
    pub active: bool,
    pub playing: bool,
    pub buffering: bool,
    pub ended: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub buffered_ms: i64,
    pub speed: f64,
    #[serde(default)]
    pub subtitle_offset_ms: i64,
    #[serde(default = "default_resize_mode")]
    pub resize_mode: String,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_tracks: Option<Vec<AudioTrack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_tracks: Option<Vec<SubtitleTrack>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadPayload {
    pub url: String,
    pub title: String,
    pub subtitle: String,
    pub artwork_url: String,
    pub subtitle_url: String,
    pub start_position_ms: i64,
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubtitleStyle {
    pub font_scale: f32,
    pub bg_opacity: f32,
    pub bottom_padding_fraction: f32,
}

fn default_resize_mode() -> String {
    "fit".into()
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
        subtitle_offset_ms: 0,
        resize_mode: default_resize_mode(),
        error: None,
        audio_tracks: Vec::new(),
        subtitle_tracks: Vec::new(),
    }
}

pub fn parse_state(raw: &str) -> Result<PlayerState, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid player state JSON: {err}"))
}

pub fn parse_state_update(raw: &str) -> Result<PlayerStateUpdate, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid player state update JSON: {err}"))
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

pub fn validate_player_volume(level: f32) -> Result<f32, String> {
    if !level.is_finite() || !(0.0..=1.0).contains(&level) {
        return Err("Player volume must be between 0.0 and 1.0".into());
    }
    Ok(level)
}

pub fn validate_resize_mode(mode: &str) -> Result<&'static str, String> {
    match mode.trim() {
        "fit" => Ok("fit"),
        "zoom" => Ok("zoom"),
        "fill" => Ok("fill"),
        other => Err(format!("Unsupported resize mode: {other}")),
    }
}

pub fn validate_subtitle_style(
    font_scale: f32,
    bg_opacity: f32,
    bottom_padding_fraction: f32,
) -> Result<SubtitleStyle, String> {
    if !font_scale.is_finite() || !(MIN_FONT_SCALE..=MAX_FONT_SCALE).contains(&font_scale) {
        return Err(format!(
            "Subtitle font_scale must be between {MIN_FONT_SCALE} and {MAX_FONT_SCALE}"
        ));
    }
    if !bg_opacity.is_finite() || !(0.0..=1.0).contains(&bg_opacity) {
        return Err("Subtitle bg_opacity must be between 0.0 and 1.0".into());
    }
    if !bottom_padding_fraction.is_finite()
        || !(0.0..=MAX_BOTTOM_PADDING).contains(&bottom_padding_fraction)
    {
        return Err(format!(
            "Subtitle bottom_padding_fraction must be between 0.0 and {MAX_BOTTOM_PADDING}"
        ));
    }
    Ok(SubtitleStyle {
        font_scale,
        bg_opacity,
        bottom_padding_fraction,
    })
}

fn validate_optional_url(raw: Option<&str>) -> Result<String, String> {
    match raw.map(str::trim) {
        None | Some("") => Ok(String::new()),
        Some(value) => validate_media_url(value),
    }
}

pub fn build_load_payload(
    url: &str,
    title: Option<String>,
    subtitle: Option<String>,
    artwork_url: Option<String>,
    subtitle_url: Option<String>,
    start_position_ms: Option<i64>,
    headers: Option<HashMap<String, String>>,
) -> Result<LoadPayload, String> {
    let valid_url = validate_media_url(url)?;
    let valid_artwork = validate_optional_url(artwork_url.as_deref())?;
    let valid_subtitle = validate_optional_url(subtitle_url.as_deref())?;
    Ok(LoadPayload {
        url: valid_url,
        title: title.unwrap_or_default(),
        subtitle: subtitle.unwrap_or_default(),
        artwork_url: valid_artwork,
        subtitle_url: valid_subtitle,
        start_position_ms: start_position_ms.unwrap_or(0).max(0),
        headers: headers.unwrap_or_default(),
    })
}

#[cfg(target_os = "android")]
mod platform {
    use jni::objects::{JString, JValue};
    use tauri::Emitter;

    use super::{
        CONTROLLER_CLASS, LoadPayload, PlayerState, STATE_EVENT, SubtitleStyle, parse_state,
        parse_state_update,
    };
    use crate::android::{app_handle, load_class, with_env};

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

    pub fn set_volume(level: f32) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(class, "setVolume", "(F)V", &[JValue::Float(level)])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_muted(muted: bool) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(
                class,
                "setMuted",
                "(Z)V",
                &[JValue::Bool(u8::from(muted))],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_controls_visible(visible: bool) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(
                class,
                "setControlsVisible",
                "(Z)V",
                &[JValue::Bool(u8::from(visible))],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_resize_mode(mode: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            let arg = env.new_string(mode).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "setResizeMode",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_subtitle_style(style: SubtitleStyle) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, CONTROLLER_CLASS)?;
            env.call_static_method(
                class,
                "setSubtitleStyle",
                "(FFF)V",
                &[
                    JValue::Float(style.font_scale),
                    JValue::Float(style.bg_opacity),
                    JValue::Float(style.bottom_padding_fraction),
                ],
            )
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
            let arg = env.new_string(track_id).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "setAudio",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&arg)],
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
        let Ok(parsed) = parse_state_update(&raw_str) else {
            return;
        };
        if let Some(app) = app_handle() {
            let _ = app.emit(STATE_EVENT, &parsed);
        }
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::{LoadPayload, PlayerState, SubtitleStyle, default_state};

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

    pub fn set_volume(_level: f32) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_muted(_muted: bool) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_controls_visible(_visible: bool) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_resize_mode(_mode: &str) -> Result<(), String> {
        Err("Native Android player is only supported on Android".into())
    }

    pub fn set_subtitle_style(_style: SubtitleStyle) -> Result<(), String> {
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
    subtitle: Option<String>,
    artwork_url: Option<String>,
    subtitle_url: Option<String>,
    start_position_ms: Option<i64>,
    headers: Option<HashMap<String, String>>,
) -> Result<(), String> {
    let payload = build_load_payload(
        &url,
        title,
        subtitle,
        artwork_url,
        subtitle_url,
        start_position_ms,
        headers,
    )?;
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
pub fn native_player_set_volume(level: f32) -> Result<(), String> {
    let valid = validate_player_volume(level)?;
    platform::set_volume(valid)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_muted(muted: bool) -> Result<(), String> {
    platform::set_muted(muted)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_controls_visible(visible: bool) -> Result<(), String> {
    platform::set_controls_visible(visible)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_resize_mode(mode: String) -> Result<(), String> {
    let valid = validate_resize_mode(&mode)?;
    platform::set_resize_mode(valid)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_subtitle_style(
    font_scale: f32,
    bg_opacity: f32,
    bottom_padding_fraction: f32,
) -> Result<(), String> {
    let style = validate_subtitle_style(font_scale, bg_opacity, bottom_padding_fraction)?;
    platform::set_subtitle_style(style)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_player_set_subtitle(
    track_id: Option<String>,
    external_url: Option<String>,
    offset_ms: Option<i64>,
) -> Result<(), String> {
    let valid_url = validate_optional_url(external_url.as_deref())?;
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
