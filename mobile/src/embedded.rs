use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindowBuilder};
use watchit_server::{EmbeddedConfig, EmbeddedServer};

use crate::android;

const MAIN_WINDOW: &str = "main";
const STARTUP_TIMEOUT_SECS: u64 = 15;

#[cfg(target_os = "android")]
const WEB_ASSETS_CLASS: &str = "app.watchit.mobile.WebAssets";

#[cfg(target_os = "android")]
const SYSTEM_BRIDGE_CLASS: &str = "app.watchit.mobile.SystemBridge";

static STARTUP_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

pub struct ManagedServer {
    server: Mutex<Option<EmbeddedServer>>,
}

impl Default for ManagedServer {
    fn default() -> Self {
        Self {
            server: Mutex::new(None),
        }
    }
}

impl ManagedServer {
    pub fn set(&self, server: EmbeddedServer) {
        *self.server.lock().unwrap() = Some(server);
    }

    pub async fn stop(&self) {
        let server = self.server.lock().unwrap().take();
        if let Some(server) = server {
            server.shutdown().await;
        }
    }
}

#[cfg(target_os = "android")]
fn resolve_web_dir(_app: &AppHandle, data_dir: &Path) -> Result<Option<PathBuf>, String> {
    Ok(Some(data_dir.join("web")))
}

#[cfg(not(target_os = "android"))]
fn resolve_web_dir(app: &AppHandle, _data_dir: &Path) -> Result<Option<PathBuf>, String> {
    let dir = app
        .path()
        .resource_dir()
        .map_err(|err| err.to_string())?
        .join("web");
    Ok(dir.exists().then_some(dir))
}

#[cfg(target_os = "android")]
fn prepare_web_dir(web_dir: Option<&Path>) -> Result<(), String> {
    use jni::objects::JValue;

    let Some(dir) = web_dir else {
        return Ok(());
    };
    let target = dir
        .to_str()
        .ok_or_else(|| "Invalid web directory encoding".to_string())?;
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
    })
}

#[cfg(not(target_os = "android"))]
fn prepare_web_dir(_web_dir: Option<&Path>) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "android")]
fn notify_startup_loading() {
    let _ = android::with_env(|env, context| {
        let class = android::load_class(env, context, SYSTEM_BRIDGE_CLASS)?;
        env.call_static_method(class, "showStartupLoading", "()V", &[])
            .map_err(|err| err.to_string())?;
        Ok(())
    });
}

#[cfg(not(target_os = "android"))]
fn notify_startup_loading() {}

#[cfg(target_os = "android")]
fn notify_startup_error(message: &str) {
    use jni::objects::JValue;

    let _ = android::with_env(|env, context| {
        let class = android::load_class(env, context, SYSTEM_BRIDGE_CLASS)?;
        let arg = env.new_string(message).map_err(|err| err.to_string())?;
        env.call_static_method(
            class,
            "showStartupError",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&arg)],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    });
}

#[cfg(not(target_os = "android"))]
fn notify_startup_error(_message: &str) {}

#[cfg(target_os = "android")]
fn notify_startup_ready() {
    let _ = android::with_env(|env, context| {
        let class = android::load_class(env, context, SYSTEM_BRIDGE_CLASS)?;
        env.call_static_method(class, "clearStartupOverlay", "()V", &[])
            .map_err(|err| err.to_string())?;
        Ok(())
    });
}

#[cfg(not(target_os = "android"))]
fn notify_startup_ready() {}

pub fn local_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

pub async fn join_startup<S, FP, FS, Shut, FShut>(
    prepare: FP,
    start_server: FS,
    shutdown: Shut,
) -> Result<S, String>
where
    FP: std::future::Future<Output = Result<(), String>>,
    FS: std::future::Future<Output = Result<S, String>>,
    Shut: FnOnce(S) -> FShut,
    FShut: std::future::Future<Output = ()>,
{
    let (prepare_result, server_result) = futures_util::future::join(prepare, start_server).await;
    match (prepare_result, server_result) {
        (Ok(()), Ok(server)) => Ok(server),
        (Err(err), Ok(server)) => {
            shutdown(server).await;
            Err(err)
        }
        (_, Err(err)) => Err(err),
    }
}

async fn start_server_async(app: AppHandle) -> Result<u16, String> {
    let data_dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
    let web_dir = resolve_web_dir(&app, &data_dir)?;
    let extract_dir = web_dir.clone();
    let prepare_handle =
        tauri::async_runtime::spawn_blocking(move || prepare_web_dir(extract_dir.as_deref()));
    let prepare_future = async move { prepare_handle.await.map_err(|err| err.to_string())? };
    let server_future = async move {
        watchit_server::start_embedded(EmbeddedConfig {
            data_dir,
            port: 0,
            web_dir,
            ffmpeg_dir: None,
        })
        .await
        .map_err(|err| err.to_string())
    };
    let server = join_startup(prepare_future, server_future, EmbeddedServer::shutdown).await?;
    let port = server.port();
    android::set_server_port(port);
    #[cfg(target_os = "android")]
    app.manage(server.monitor_downloads(crate::background::show));
    app.state::<ManagedServer>().set(server);
    Ok(port)
}

fn navigate_main_window(app: &AppHandle, port: u16) -> Result<(), String> {
    let url = Url::parse(&local_url(port)).map_err(|err| err.to_string())?;
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        return window.navigate(url).map_err(|err| err.to_string());
    }
    WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(url))
        .build()
        .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn launch_async(app: AppHandle) {
    if STARTUP_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return;
    }
    notify_startup_loading();
    tauri::async_runtime::spawn(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(STARTUP_TIMEOUT_SECS),
            start_server_async(app.clone()),
        )
        .await;
        STARTUP_IN_PROGRESS.store(false, Ordering::SeqCst);
        match result {
            Ok(Ok(port)) => match navigate_main_window(&app, port) {
                Ok(()) => notify_startup_ready(),
                Err(err) => notify_startup_error(&err),
            },
            Ok(Err(err)) => notify_startup_error(&err),
            Err(_) => notify_startup_error("Watchit took too long to start. Tap Retry to try again."),
        }
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_watchit_mobile_SystemBridge_onRetryStartup(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
) {
    if let Some(app) = android::app_handle() {
        launch_async(app.clone());
    }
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
