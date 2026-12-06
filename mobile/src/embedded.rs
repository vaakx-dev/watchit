use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager, RunEvent};
use watchit_server::{EmbeddedConfig, EmbeddedServer};

use crate::android;

#[cfg(target_os = "android")]
const WEB_ASSETS_CLASS: &str = "app.watchit.mobile.WebAssets";

pub struct ManagedServer {
    server: Mutex<Option<EmbeddedServer>>,
}

impl ManagedServer {
    pub async fn stop(&self) {
        let server = self.server.lock().unwrap().take();
        if let Some(server) = server {
            server.shutdown().await;
        }
    }
}

#[cfg(target_os = "android")]
fn prepare_web_dir(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    use jni::objects::JValue;

    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|err| err.to_string())?
        .join("web");
    let target = dir
        .to_str()
        .ok_or_else(|| "Invalid web cache directory encoding".to_string())?;
    android::with_env(|env, context| {
        let class = android::load_class(env, context, WEB_ASSETS_CLASS)?;
        let dir_arg = env.new_string(target).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            "extract",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(context), JValue::Object(&dir_arg)],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    })?;
    Ok(Some(dir))
}

#[cfg(not(target_os = "android"))]
fn prepare_web_dir(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let dir = app
        .path()
        .resource_dir()
        .map_err(|err| err.to_string())?
        .join("web");
    Ok(dir.exists().then_some(dir))
}

pub fn local_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

pub fn start(app: &AppHandle) -> Result<u16, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    let web_dir = prepare_web_dir(app)?;
    let server = start_at(data_dir, web_dir)?;
    let port = server.port();
    android::set_server_port(port);
    app.manage(ManagedServer {
        server: Mutex::new(Some(server)),
    });
    Ok(port)
}

fn start_at(data_dir: PathBuf, web_dir: Option<PathBuf>) -> Result<EmbeddedServer, Box<dyn std::error::Error>> {
    let server = tauri::async_runtime::block_on(watchit_server::start_embedded(EmbeddedConfig {
        data_dir,
        port: 0,
        web_dir,
        ffmpeg_dir: None,
    }))?;
    Ok(server)
}

pub fn on_run_event(app: &AppHandle, event: RunEvent) {
    let RunEvent::ExitRequested { api, .. } = event else {
        return;
    };
    let Some(state) = app.try_state::<ManagedServer>() else {
        return;
    };
    if state.server.lock().unwrap().is_none() {
        return;
    }
    api.prevent_exit();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        app.state::<ManagedServer>().stop().await;
        app.exit(0);
    });
}

pub fn web_index_exists(dir: &Path) -> bool {
    dir.join("index.html").is_file()
}
