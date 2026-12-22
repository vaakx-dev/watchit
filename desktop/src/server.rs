use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager, RunEvent};
use watchit_server::{Config, Server};

use crate::media_controls::MediaControls;
use crate::player::Player;
use crate::recovery;
use crate::taskbar::Taskbar;
use crate::tools;
use crate::window_state::StateSaver;

const DEFAULT_PORT: u16 = 7171;

pub struct EmbeddedServer {
    server: Mutex<Option<Server>>,
}

impl EmbeddedServer {
    pub async fn stop(&self) {
        let server = self.server.lock().unwrap().take();
        if let Some(server) = server {
            server.shutdown().await;
        }
    }
}

pub fn start(app: &AppHandle) -> anyhow::Result<u16> {
    let data_dir = match std::env::var_os("WATCHIT_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_data_dir()?,
    };
    let web_dir = match std::env::var_os("WATCHIT_WEB_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().resource_dir()?.join("web"),
    };
    let listen = match std::env::var("WATCHIT_LISTEN") {
        Ok(address) => address.parse()?,
        Err(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
    };
    let server = tauri::async_runtime::block_on(watchit_server::start(Config {
        data_dir,
        listen,
        web_dir: Some(web_dir),
        ffmpeg_dir: tools::ffmpeg_dir(),
        torrent_port: watchit_server::default_torrent_port(),
    }))?;
    let port = server.addr().port();
    app.manage(EmbeddedServer {
        server: Mutex::new(Some(server)),
    });
    Ok(port)
}

pub async fn shutdown_services(app: &AppHandle) {
    if let Some(saver) = app.try_state::<StateSaver>() {
        saver.flush();
    }
    if let Some(controls) = app.try_state::<MediaControls>() {
        controls.shutdown();
    }
    if let Some(taskbar) = app.try_state::<Taskbar>() {
        taskbar.shutdown();
    }
    if let Some(player) = app.try_state::<Player>() {
        player.shutdown();
    }
    app.state::<EmbeddedServer>().stop().await;
    recovery::mark_clean_exit(app);
}

pub fn on_run_event(app: &AppHandle, event: RunEvent) {
    let RunEvent::ExitRequested { api, .. } = event else {
        return;
    };
    let state = app.state::<EmbeddedServer>();
    if state.server.lock().unwrap().is_none() {
        return;
    }
    api.prevent_exit();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        shutdown_services(&app).await;
        app.exit(0);
    });
}
