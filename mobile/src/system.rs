use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "android")]
const BRIDGE_CLASS: &str = "app.watchit.mobile.SystemBridge";

#[cfg(target_os = "android")]
const DEEP_LINK_EVENT: &str = "deep-link";

#[cfg(target_os = "android")]
const PERMISSIONS_EVENT: &str = "permissions-changed";

static PENDING_DEEP_LINK: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageInfo {
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PermissionStatus {
    pub granted: bool,
    pub can_request: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct AndroidPermissions {
    pub notifications: PermissionStatus,
    pub install_updates: PermissionStatus,
    pub battery_optimization: PermissionStatus,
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

pub fn validate_permission_name(name: &str) -> Result<&'static str, String> {
    match name.trim() {
        "notifications" => Ok("notifications"),
        "install_updates" => Ok("install_updates"),
        "battery_optimization" => Ok("battery_optimization"),
        other => Err(format!("Unsupported permission name: {other}")),
    }
}

pub fn parse_storage_info(raw: &str) -> Result<StorageInfo, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid storage info JSON: {err}"))
}

pub fn parse_permissions(raw: &str) -> Result<AndroidPermissions, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid permissions JSON: {err}"))
}

pub fn store_pending_deep_link(url: String) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return;
    }
    *PENDING_DEEP_LINK.lock().unwrap() = Some(trimmed.to_string());
}

pub fn take_pending_deep_link_value() -> Option<String> {
    PENDING_DEEP_LINK.lock().unwrap().take()
}

#[cfg(target_os = "android")]
mod platform {
    use jni::objects::{JString, JValue};
    use tauri::Emitter;

    use super::{
        AndroidPermissions, BRIDGE_CLASS, DEEP_LINK_EVENT, PERMISSIONS_EVENT, StorageInfo,
        parse_permissions, parse_storage_info, store_pending_deep_link,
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

    pub fn get_permissions() -> Result<AndroidPermissions, String> {
        let raw = with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let obj = env
                .call_static_method(
                    class,
                    "permissionsJson",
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
        parse_permissions(&raw)
    }

    pub fn request_permission(name: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let arg = env.new_string(name).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "requestPermission",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn open_app_settings() -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(class, "openAppSettings", "()V", &[])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn is_tv() -> bool {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let value = env
                .call_static_method(
                    class,
                    "isTv",
                    "(Landroid/content/Context;)Z",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .z()
                .map_err(|err| err.to_string())?;
            Ok(value)
        })
        .unwrap_or(false)
    }

    pub fn take_kotlin_pending_deep_link() -> Option<String> {
        let raw = with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let obj = env
                .call_static_method(class, "takePendingDeepLink", "()Ljava/lang/String;", &[])
                .map_err(|err| err.to_string())?
                .l()
                .map_err(|err| err.to_string())?;
            if obj.is_null() {
                return Ok(String::new());
            }
            let jstr = JString::from(obj);
            let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
            Ok(String::from(value))
        })
        .ok()?;
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    pub fn copy_sensitive_text(text: &str) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let arg = env.new_string(text).map_err(|err| err.to_string())?;
            env.call_static_method(
                class,
                "copySensitiveText",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(context), JValue::Object(&arg)],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_system_bars_theme(light: bool) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(
                class,
                "setSystemBarsTheme",
                "(Z)V",
                &[JValue::Bool(u8::from(light))],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn set_shake_to_report(enabled: bool) -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(
                class,
                "setShakeToReport",
                "(Landroid/content/Context;Z)V",
                &[JValue::Object(context), JValue::Bool(u8::from(enabled))],
            )
            .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn get_shake_to_report() -> bool {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let value = env
                .call_static_method(
                    class,
                    "getShakeToReport",
                    "(Landroid/content/Context;)Z",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .z()
                .map_err(|err| err.to_string())?;
            Ok(value)
        })
        .unwrap_or(true)
    }

    pub fn trigger_report_problem() -> Result<(), String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            env.call_static_method(class, "triggerReportProblem", "()V", &[])
                .map_err(|err| err.to_string())?;
            Ok(())
        })
    }

    pub fn diagnostics_text() -> Result<String, String> {
        with_env(|env, context| {
            let class = load_class(env, context, BRIDGE_CLASS)?;
            let obj = env
                .call_static_method(
                    class,
                    "diagnosticsText",
                    "(Landroid/content/Context;)Ljava/lang/String;",
                    &[JValue::Object(context)],
                )
                .map_err(|err| err.to_string())?
                .l()
                .map_err(|err| err.to_string())?;
            if obj.is_null() {
                return Ok(String::new());
            }
            let jstr = JString::from(obj);
            let value = env.get_string(&jstr).map_err(|err| err.to_string())?;
            Ok(String::from(value))
        })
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
        store_pending_deep_link(value.clone());
        if let Some(app) = app_handle() {
            let _ = app.emit(DEEP_LINK_EVENT, value);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_watchit_mobile_SystemBridge_onPermissionsChanged(
        mut env: jni::JNIEnv,
        _class: jni::objects::JClass,
        state_json: JString,
    ) {
        let Ok(raw) = env.get_string(&state_json) else {
            return;
        };
        let raw_str = String::from(raw);
        let Ok(parsed) = parse_permissions(&raw_str) else {
            return;
        };
        if let Some(app) = app_handle() {
            let _ = app.emit(PERMISSIONS_EVENT, parsed);
        }
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::{AndroidPermissions, PermissionStatus, StorageInfo};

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

    pub fn get_permissions() -> Result<AndroidPermissions, String> {
        let granted = PermissionStatus {
            granted: true,
            can_request: false,
        };
        Ok(AndroidPermissions {
            notifications: granted,
            install_updates: granted,
            battery_optimization: granted,
        })
    }

    pub fn request_permission(_name: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn open_app_settings() -> Result<(), String> {
        Ok(())
    }

    pub fn is_tv() -> bool {
        false
    }

    pub fn take_kotlin_pending_deep_link() -> Option<String> {
        None
    }

    pub fn copy_sensitive_text(_text: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn set_system_bars_theme(_light: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn set_shake_to_report(_enabled: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn get_shake_to_report() -> bool {
        true
    }

    pub fn trigger_report_problem() -> Result<(), String> {
        Ok(())
    }

    pub fn diagnostics_text() -> Result<String, String> {
        Ok(String::new())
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

#[tauri::command]
pub fn native_get_permissions() -> Result<AndroidPermissions, String> {
    platform::get_permissions()
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_request_permission(name: String) -> Result<(), String> {
    let valid = validate_permission_name(&name)?;
    platform::request_permission(valid)
}

#[tauri::command]
pub fn native_open_app_settings() -> Result<(), String> {
    platform::open_app_settings()
}

#[tauri::command]
pub fn take_pending_deep_link() -> Option<String> {
    take_pending_deep_link_value().or_else(platform::take_kotlin_pending_deep_link)
}

#[tauri::command]
pub fn native_take_pending_deep_link() -> Option<String> {
    take_pending_deep_link()
}

#[tauri::command]
pub fn native_is_tv() -> bool {
    platform::is_tv()
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_copy_sensitive_text(text: String) -> Result<(), String> {
    platform::copy_sensitive_text(&text)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_set_system_bars_theme(light: bool) -> Result<(), String> {
    platform::set_system_bars_theme(light)
}

#[tauri::command(rename_all = "snake_case")]
pub fn native_set_shake_to_report(enabled: bool) -> Result<(), String> {
    platform::set_shake_to_report(enabled)
}

#[tauri::command]
pub fn native_get_shake_to_report() -> bool {
    platform::get_shake_to_report()
}

#[tauri::command]
pub fn native_trigger_report_problem() -> Result<(), String> {
    platform::trigger_report_problem()
}

#[tauri::command]
pub fn native_get_diagnostics() -> Result<String, String> {
    platform::diagnostics_text()
}
