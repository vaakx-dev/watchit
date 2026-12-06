use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use watchit_core::{AppError, AppResult};

pub const MIN_SUBTITLE_OFFSET_MS: i32 = -10_000;
pub const MAX_SUBTITLE_OFFSET_MS: i32 = 10_000;
pub const MIN_PLAYBACK_RATE: f32 = 0.5;
pub const MAX_PLAYBACK_RATE: f32 = 2.5;
pub const DEFAULT_PLAYBACK_RATE: f32 = 1.0;

const MAX_SERIES_ID_LEN: usize = 128;
const MAX_LANG_LEN: usize = 32;
const MAX_GROUP_LEN: usize = 128;

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export_to = "profiles/")]
pub struct ShowPreferences {
    pub series_id: String,
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_offset_ms: i32,
    pub playback_rate: f32,
    pub preferred_group: Option<String>,
    pub updated_at: i64,
}

impl ShowPreferences {
    pub fn defaults(series_id: String) -> Self {
        Self {
            series_id,
            audio_lang: None,
            subtitle_lang: None,
            subtitle_offset_ms: 0,
            playback_rate: DEFAULT_PLAYBACK_RATE,
            preferred_group: None,
            updated_at: 0,
        }
    }

    pub fn apply(mut self, patch: &ShowPreferencesPatch, updated_at: i64) -> AppResult<Self> {
        if let Some(audio_lang) = &patch.audio_lang {
            self.audio_lang = normalize_text(audio_lang.as_deref(), MAX_LANG_LEN, "audio_lang")?;
        }
        if let Some(subtitle_lang) = &patch.subtitle_lang {
            self.subtitle_lang = normalize_text(subtitle_lang.as_deref(), MAX_LANG_LEN, "subtitle_lang")?;
        }
        if let Some(offset) = patch.subtitle_offset_ms {
            self.subtitle_offset_ms = offset.clamp(MIN_SUBTITLE_OFFSET_MS, MAX_SUBTITLE_OFFSET_MS);
        }
        if let Some(rate) = patch.playback_rate {
            if !rate.is_finite() {
                return Err(AppError::bad_request("playback_rate must be a finite number."));
            }
            self.playback_rate = rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE);
        }
        if let Some(preferred_group) = &patch.preferred_group {
            self.preferred_group = normalize_text(preferred_group.as_deref(), MAX_GROUP_LEN, "preferred_group")?;
        }
        self.updated_at = updated_at;
        Ok(self)
    }
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "profiles/")]
pub struct ShowPreferencesPatch {
    #[serde(default, deserialize_with = "present")]
    #[ts(optional = nullable, as = "Option<String>")]
    pub audio_lang: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[ts(optional = nullable, as = "Option<String>")]
    pub subtitle_lang: Option<Option<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub subtitle_offset_ms: Option<i32>,
    #[serde(default)]
    #[ts(optional)]
    pub playback_rate: Option<f32>,
    #[serde(default, deserialize_with = "present")]
    #[ts(optional = nullable, as = "Option<String>")]
    pub preferred_group: Option<Option<String>>,
}

pub fn normalize_series_id(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let base = trimmed.split(':').next().unwrap_or_default().trim();
    let len = base.chars().count();
    if !(1..=MAX_SERIES_ID_LEN).contains(&len) || base.chars().any(char::is_control) {
        return Err(AppError::bad_request("Invalid series identifier."));
    }
    Ok(base.to_owned())
}

fn normalize_text(value: Option<&str>, limit: usize, field: &str) -> AppResult<Option<String>> {
    let Some(value) = value else { return Ok(None) };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > limit || trimmed.chars().any(char::is_control) {
        return Err(AppError::bad_request(format!("{field} must be at most {limit} printable characters.")));
    }
    Ok(Some(trimmed.to_owned()))
}
