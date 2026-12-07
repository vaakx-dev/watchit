#[cfg(target_os = "android")]
const SERVICE_CLASS: &str = "app.watchit.mobile.WatchitTorrentService";

#[cfg(target_os = "android")]
const STOP_EVENT: &str = "background-stop-requested";

#[cfg(target_os = "android")]
fn update_service(active: bool, title: &str, subtitle: &str) -> Result<(), String> {
    use jni::objects::JValue;

    use crate::android::{load_class, with_env};

    with_env(|env, context| {
        let class = load_class(env, context, SERVICE_CLASS)?;
        let title_arg = env.new_string(title).map_err(|err| err.to_string())?;
        let subtitle_arg = env.new_string(subtitle).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            "setActivity",
            "(Landroid/content/Context;ZLjava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(context),
                JValue::Bool(u8::from(active)),
                JValue::Object(&title_arg),
                JValue::Object(&subtitle_arg),
            ],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })
}

#[cfg(not(target_os = "android"))]
fn update_service(_active: bool, _title: &str, _subtitle: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
fn pause_local_transfers() {
    let port = crate::android::server_port();
    if port == 0 {
        return;
    }
    let url = format!("http://127.0.0.1:{port}/api/transfers/pause-all");
    tauri::async_runtime::spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        if let Ok(client) = client {
            let _ = client.post(url).send().await;
        }
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_watchit_mobile_WatchitTorrentService_onStopRequested(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
) {
    use tauri::Emitter;

    if let Some(app) = crate::android::app_handle() {
        let _ = app.emit(STOP_EVENT, ());
    }
    pause_local_transfers();
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_background_activity(
    active: bool,
    title: Option<String>,
    subtitle: Option<String>,
) -> Result<(), String> {
    update_service(
        active,
        title.as_deref().unwrap_or(""),
        subtitle.as_deref().unwrap_or(""),
    )
}
