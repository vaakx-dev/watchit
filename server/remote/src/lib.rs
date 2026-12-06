pub mod address;
mod qr;
mod routes;
mod status;
pub mod tailscale;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::routing::{get, put};
use ts_rs::{Config, ExportError, TS};
use watchit_core::Singleflight;

pub use status::{Address, AddressKind, RemoteStatus};
pub use tailscale::{Sharing, SharingChange, TailscaleState, TailscaleStatus};

const PROBE_TTL: Duration = Duration::from_secs(5);

struct ProbeCache {
    cached: Mutex<Option<(Instant, TailscaleStatus)>>,
    flights: Singleflight<(), TailscaleStatus>,
}

#[derive(Clone)]
pub struct Remote {
    listen: SocketAddr,
    probe: Arc<ProbeCache>,
}

impl Remote {
    pub fn new(listen: SocketAddr) -> Self {
        Self {
            listen,
            probe: Arc::new(ProbeCache {
                cached: Mutex::new(None),
                flights: Singleflight::new(),
            }),
        }
    }

    pub(crate) async fn tailscale(&self) -> TailscaleStatus {
        if let Some((at, status)) = self.probe.cached.lock().unwrap().as_ref()
            && at.elapsed() < PROBE_TTL
        {
            return status.clone();
        }
        let listen = self.listen;
        let cache = &self.probe;
        cache
            .flights
            .run((), || async move {
                let status = tailscale::probe(listen).await;
                *cache.cached.lock().unwrap() = Some((Instant::now(), status.clone()));
                status
            })
            .await
    }

    pub(crate) fn invalidate_probe(&self) {
        *self.probe.cached.lock().unwrap() = None;
    }
}

pub fn router(remote: Remote) -> Router {
    Router::new()
        .route("/api/remote", get(routes::status))
        .route("/api/remote/tailscale", put(routes::share))
        .with_state(remote)
}

pub fn export_types(config: &Config) -> Result<(), ExportError> {
    RemoteStatus::export_all(config)?;
    SharingChange::export_all(config)
}
