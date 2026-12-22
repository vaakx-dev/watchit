pub mod about;
mod api;
mod auth;
mod compression;
mod maintenance;
mod origin;
mod torrent_sources;
mod torrent_titles;
mod web;

pub use watchit_playback::SOURCE_FFMPEG_DIR;
pub use watchit_torrents::{DownloadAction, DownloadStatus, configured_listen_port as default_torrent_port};

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use watchit_core::{Background, Context};

const DRAIN: Duration = Duration::from_secs(5);
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(600);

fn start_checkpointing(context: &Context) {
    let db = context.db.clone();
    let stopping = context.background.stopping();
    context.background.spawn(async move {
        let mut stopping = std::pin::pin!(stopping);
        if let Err(error) = db.optimize().await {
            tracing::warn!(%error, "initial database optimize failed");
        }
        let mut interval = tokio::time::interval(CHECKPOINT_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Err(error) = db.checkpoint().await {
                        tracing::warn!(%error, "database checkpoint failed");
                    }
                }
                () = &mut stopping => {
                    if let Err(error) = db.checkpoint().await {
                        tracing::warn!(%error, "final database checkpoint failed");
                    }
                    return;
                }
            }
        }
    });
}

pub struct Config {
    pub data_dir: PathBuf,
    pub listen: SocketAddr,
    pub web_dir: Option<PathBuf>,
    pub ffmpeg_dir: PathBuf,
    pub torrent_port: Option<u16>,
}

pub struct Server {
    torrents: watchit_torrents::Torrents,
    addr: SocketAddr,
    background: Background,
    http: JoinHandle<()>,
}

impl Server {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub async fn shutdown(mut self) {
        self.background.stop();
        if tokio::time::timeout(DRAIN, &mut self.http).await.is_err() {
            self.http.abort();
        }
        self.background.finished().await;
    }
}

pub struct EmbeddedConfig {
    pub data_dir: PathBuf,
    pub port: u16,
    pub web_dir: Option<PathBuf>,
    pub ffmpeg_dir: Option<PathBuf>,
    pub torrent_port: Option<u16>,
}

#[derive(Clone)]
pub struct ShutdownHandle {
    background: Background,
}

impl ShutdownHandle {
    pub fn stop(&self) {
        self.background.stop();
    }
}

pub struct EmbeddedServer {
    pub port: u16,
    pub addr: SocketAddr,
    pub shutdown_handle: ShutdownHandle,
    server: Server,
}

impl EmbeddedServer {
    pub fn monitor_downloads(
        &self,
        publish: impl FnMut(Option<DownloadStatus>) + Send + 'static,
    ) -> tokio::sync::mpsc::UnboundedSender<DownloadAction> {
        self.server.torrents.monitor_downloads(publish)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown_handle.clone()
    }

    pub async fn shutdown(self) {
        self.server.shutdown().await;
    }
}

pub async fn start_embedded(config: EmbeddedConfig) -> anyhow::Result<EmbeddedServer> {
    let ffmpeg_dir = config.ffmpeg_dir.unwrap_or_else(|| config.data_dir.join("ffmpeg"));
    let server = start(Config {
        data_dir: config.data_dir,
        listen: SocketAddr::from(([127, 0, 0, 1], config.port)),
        web_dir: config.web_dir,
        ffmpeg_dir,
        torrent_port: config.torrent_port,
    })
    .await?;
    let addr = server.addr();
    let shutdown_handle = ShutdownHandle {
        background: server.background.clone(),
    };
    Ok(EmbeddedServer {
        port: addr.port(),
        addr,
        shutdown_handle,
        server,
    })
}

pub async fn start(config: Config) -> anyhow::Result<Server> {
    let context = Context::open(config.data_dir)?;
    let listener = TcpListener::bind(config.listen).await?;
    let addr = listener.local_addr()?;
    let (mut router, torrents) = api::router(&context, addr, &config.ffmpeg_dir, config.torrent_port)?;
    start_checkpointing(&context);
    if let Some(web_dir) = &config.web_dir {
        router = router.merge(web::router(web_dir));
    }
    let app = router
        .layer(axum::middleware::from_fn(compression::mark_loopback))
        .layer(compression::layer())
        .into_make_service_with_connect_info::<SocketAddr>();
    let stopping = context.background.stopping();
    let http = tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, app).with_graceful_shutdown(stopping).await {
            tracing::error!(%error, "server stopped");
        }
    });
    Ok(Server {
        torrents,
        addr,
        background: context.background,
        http,
    })
}
