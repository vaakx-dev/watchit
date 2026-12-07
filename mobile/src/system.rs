use serde::{Deserialize, Serialize};

#[cfg(target_os = "android")]
const BRIDGE_CLASS: &str = "app.watchit.mobile.SystemBridge";

#[cfg(target_os = "android")]
const BACK_EVENT: &str = "watchit-back";

#[cfg(target_os = "android")]
const DEEP_LINK_EVENT: &str = "deep-link";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageInfo {
    pub free_bytes: u64,
    pub total_bytes: u64,
}

pub fn validate_brightness(level: f32) -> Result<f32, String> {
    if !level.is_finite() || level > 1.0 {
        return Err("Brightness must be <= 1.0 (or < 0 for system default)".into());
    }
    Ok(level)
}

pub fn validate_volume(level: f32) -> Result<f32, String> {
    if !level.is_finite() || !(0.0..=1.0).contains(&level) {
        return Err("Volume must be between 0.0 and 1.0".into());
    }
    Ok(level)
}

pub fn validate_haptic_kind(kind: &str) -> Result<&'static str, String> {
    match kind.trim() {
        "light" => Ok("light"),
        "medium" => Ok("medium"),
        "heavy" => Ok("heavy"),
        "long_press" => Ok("long_press"),
        other => Err(format!("Unsupported haptic kind: {other}")),
    }
}

pub fn parse_storage_info(raw: &str) -> Result<StorageInfo, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid storage info JSON: {err}"))
}

#[cfg(target_os = "android")]
mod platform {
    use jni::objects::{JString, JValue};
    use tauri::Emitter;

    use super::{
        BACK_EVENT, BRIDGE_CLASS, DEEP_LINK_EVENT, StorageInfo, parse_storage_info,
    };
    use crate::android::{app_handle, load_class, with_env};

    pub fn set_orientation_lock(locked: bool) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(
                class,
                "setOrientationLock",
                "(Z)V",
                &[JValue::Bool(u8::from(locked))],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_brightness(level: f32) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(class, "setBrightness", "(F)V", &[JValue::Float(level)])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn get_brightness() -> Result<f32, String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let value = env
                .call_static_method(
                    class,
                    "getBrightness",
                    "(Landroid/content/Context;)F",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .f()
                .map_err(|err| err.to_string())?;
            Ok(value)
        })
    }

    pub fn set_volume(level: f32) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(
                class,
                "setVolume",
                "(Landroid/content/Context;F)V",
                &[JValue::Object(context), JValue::Float(level)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn get_volume() -> Result<f32, String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let value = env
                .call_static_method(
                    class,
                    "getVolume",
                    "(Landroid/content/Context;)F",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .f()
                .map_err(|err| err.to_string())?;
            Ok(value)
        })
    }

    pub fn storage_info() -> Result<StorageInfo, String> {
        let raw = with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let obj = env
                .call_static_method(
                    class,
                    "storageInfo",
                    "(Landroid/content/Context;)Ljava/lang/String;",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .l()
                .map_err(|err| err.to_string())?;
            let jstr = JString::from(obj);
            let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
            Ok(String::from(value))
        })?;
        parse_storage_info(&raw)
    }

    pub fn haptic(kind: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let arg = env.new_string(kind).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "haptic",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_watchit_mobile_SystemBridge_onBackPressed(
        _env: jni::JNIEnv,
        _class: jni::objects::JClass,
    ) {
        if let Some(app) = app_handle() {
            let _ = app.emit(BACK_EVENT, ());
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_watchit_mobile_SystemBridge_onDeepLink(
        mut env: jni::JNIEnv,
        _class: jni::objects::JClass,
        url: JString,
    ) {
        let Ok(raw) = env.get_string(&url) else {
            return;
        };
        let value = String::from(raw);
        if value.trim().is_empty() {
            return;
        }
        if let Some(app) = app_handle() {
            let _ = app.emit(DEEP_LINK_EVENT, value);
        }
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::StorageInfo;

    pub fn set_orientation_lock(_locked: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn set_brightness(_level: f32) -> Result<(), String> {
        Ok(())
    }

    pub fn get_brightness() -> Result<f32, String> {
        Ok(0.5)
    }

    pub fn set_volume(_level: f32) -> Result<(), String> {
        Ok(())
    }

    pub fn get_volume() -> Result<f32, String> {
        Ok(0.5)
    }

    pub fn storage_info() -> Result<StorageInfo, String> {
        Ok(StorageInfo {
            free_bytes: 0,
            total_bytes: 0,
        })
    }

    pub fn haptic(_kind: &str) -> Result<(), String> {
        Ok(())
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_set_orientation_lock(locked: bool) -> Result<(), String> {
    platform::set_orientation_lock(locked)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_set_brightness(level: f32) -> Result<(), String> {
    let valid = validate_brightness(level)?;
    platform::set_brightness(valid)
}

#[tauri::command]
pub fn native_get_brightness() -> Result<f32, String> {
    platform::get_brightness()
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_set_volume(level: f32) -> Result<(), String> {
    let valid = validate_volume(level)?;
    platform::set_volume(valid)
}

#[tauri::command]
pub fn native_get_volume() -> Result<f32, String> {
    platform::get_volume()
}

#[tauri::command]
pub fn native_storage_info() -> Result<StorageInfo, String> {
    platform::storage_info()
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_haptic(kind: String) -> Result<(), String> {
    let valid = validate_haptic_kind(&kind)?;
    platform::haptic(valid)
}
