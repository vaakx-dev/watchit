#[cfg(target_os = "android")]
const SERVICE_CLASS: &str = "app.watchit.mobile.WatchitTorrentService";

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
