pub mod about;
mod api;
mod auth;
mod compression;
mod origin;
mod torrent_sources;
mod torrent_titles;
mod web;

pub use watchit_playback::SOURCE_FFMPEG_DIR;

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
}

pub struct Server {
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

pub async fn start(config: Config) -> anyhow::Result<Server> {
    let context = Context::open(config.data_dir)?;
    start_checkpointing(&context);
    let listener = TcpListener::bind(config.listen).await?;
    let addr = listener.local_addr()?;
    let mut router = api::router(&context, addr, &config.ffmpeg_dir)?;
    if let Some(web_dir) = &config.web_dir {
        router = router.merge(web::router(web_dir));
    }
    let app = router.layer(compression::layer()).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = context.background.stopping();
    let http = tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, app).with_graceful_shutdown(stopping).await {
            tracing::error!(%error, "server stopped");
        }
    });
    Ok(Server {
        addr,
        background: context.background,
        http,
    })
}
