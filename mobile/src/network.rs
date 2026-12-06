use serde::{Deserialize, Serialize};

#[cfg(target_os = "android")]
const MONITOR_CLASS: &str = "app.watchit.mobile.NetworkMonitor";

#[cfg(target_os = "android")]
const NETWORK_EVENT: &str = "network-changed";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkState {
    pub connected: bool,
    pub wifi: bool,
    pub cellular: bool,
    pub vpn: bool,
}

pub fn parse_state(raw: &str) -> Result<NetworkState, String> {
    serde_json::from_str(raw).map_err(|err| format!("Invalid network state JSON: {err}"))
}

#[cfg(target_os = "android")]
pub fn start_monitor() {
    use jni::objects::JValue;

    use crate::android::{load_class, with_env};

    let _ = with_env(|env, context| {
        let class = load_class(env, context, MONITOR_CLASS)?;
        env.call_static_method(
            class,
            "start",
            "(Landroid/content/Context;)V",
            &[JValue::Object(context)],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    });
}

#[cfg(not(target_os = "android"))]
pub fn start_monitor() {}

#[cfg(target_os = "android")]
fn trigger_local_sync() {
    let port = crate::android::server_port();
    if port == 0 {
        return;
    }
    let url = format!("http://127.0.0.1:{port}/api/sync/now");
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
pub extern "system" fn Java_app_watchit_mobile_NetworkMonitor_onNetworkChanged(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    state_json: jni::objects::JString,
) {
    use tauri::Emitter;

    let Ok(raw) = env.get_string(&state_json) else {
        return;
    };
    let raw_str = String::from(raw);
    let Ok(parsed) = parse_state(&raw_str) else {
        return;
    };
    if let Some(app) = crate::android::app_handle() {
        let _ = app.emit(NETWORK_EVENT, &parsed);
    }
    if parsed.connected {
        trigger_local_sync();
    }
}
