use jni::objects::JValue;
use tauri::Manager;
use tokio::sync::mpsc::UnboundedSender;
use watchit_server::{DownloadAction, DownloadStatus};

use crate::android::{app_handle, load_class, with_env};

const SERVICE_CLASS: &str = "app.watchit.mobile.WatchitTorrentService";

fn subtitle(status: &DownloadStatus) -> String {
    let name = status.name.clone().unwrap_or_else(|| format!("{} downloads", status.count));
    if status.paused {
        return format!("{name} • Paused");
    }
    let mut parts = vec![name];
    if let Some(percent) = status.percent {
        parts.push(format!("{percent}%"));
    }
    let speed = status.bytes_per_second;
    if speed > 0 {
        parts.push(match speed {
            1..1024 => format!("{speed} B/s"),
            1024..1048576 => format!("{:.0} KB/s", speed as f64 / 1024.0),
            _ => format!("{:.1} MB/s", speed as f64 / 1048576.0),
        });
    }
    if let Some(seconds) = status.eta_seconds.filter(|value| *value > 0) {
        let minutes = seconds.div_ceil(60);
        parts.push(match seconds {
            1..60 => format!("{seconds}s left"),
            60..3600 => format!("{minutes}m left"),
            _ => format!("{}h {}m left", minutes / 60, minutes % 60),
        });
    }
    parts.join(" • ")
}

pub fn show(status: Option<DownloadStatus>) {
    let status = status.as_ref();
    let progress = status.and_then(|item| item.percent).map_or(-1, i32::from);
    let paused = status.is_some_and(|item| item.paused);
    let text = status.map(subtitle).unwrap_or_default();
    let result = with_env(|env, context| {
        let class = load_class(env, context, SERVICE_CLASS)?;
        let title = env.new_string("Watchit Downloads").map_err(|err| err.to_string())?;
        let subtitle = env.new_string(text).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            "setActivity",
            "(Landroid/content/Context;ZLjava/lang/String;Ljava/lang/String;IZ)V",
            &[
                JValue::Object(context),
                JValue::Bool(u8::from(status.is_some())),
                JValue::Object(&title),
                JValue::Object(&subtitle),
                JValue::Int(progress),
                JValue::Bool(u8::from(paused)),
            ],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        eprintln!("Failed to update the download notification: {error}");
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_watchit_mobile_WatchitTorrentService_onDownloadAction(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    action: jni::objects::JString,
) -> jni::sys::jboolean {
    let Ok(action) = env.get_string(&action) else {
        return 0;
    };
    let action = match String::from(action).as_str() {
        "pause" => DownloadAction::Pause,
        "resume" => DownloadAction::Resume,
        "stop" => DownloadAction::Stop,
        _ => return 0,
    };
    let sender = app_handle().and_then(|app| app.try_state::<UnboundedSender<DownloadAction>>());
    u8::from(sender.is_some_and(|sender| sender.send(action).is_ok()))
}
