use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Extension, State};
use axum::http::{HeaderValue, header};
use axum::middleware;
use axum::routing::{any, post};
use axum::{Json, Router};
use serde::Serialize;
use tower_http::set_header::SetResponseHeaderLayer;
use watchit_artwork::Artwork;
use watchit_catalog::Catalog;
use watchit_core::{AppError, AppResult, Context, Viewer};
use watchit_library::Library;
use watchit_party::Party;
use watchit_playback::Playback;
use watchit_profiles::Profiles;
use watchit_remote::Remote;
use watchit_sync::SyncService;
use watchit_torrents::Torrents;

use crate::auth::{Auth, authenticate, require_viewer};
use crate::origin::reject_cross_origin_writes;
use crate::torrent_sources::TorrentSources;
use crate::torrent_titles::CatalogTitles;

#[derive(Clone)]
struct PauseAllState {
    torrents: Torrents,
    sync: SyncService,
}

#[derive(Serialize)]
struct PauseAllResponse {
    paused_transfers: usize,
    paused_downloads: usize,
    total_paused: usize,
}

async fn pause_all_transfers(
    State(state): State<PauseAllState>,
    viewer: Option<Extension<Viewer>>,
    connect: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult<Json<PauseAllResponse>> {
    let loopback = connect.is_some_and(|Extension(info)| info.0.ip().is_loopback());
    if viewer.is_none() && !loopback {
        return Err(AppError::signed_out());
    }
    let paused_transfers = state.torrents.pause_all().await?;
    let paused_downloads = state.sync.pause_all_downloads();
    Ok(Json(PauseAllResponse {
        paused_transfers,
        paused_downloads,
        total_paused: paused_transfers + paused_downloads,
    }))
}

async fn not_found() -> AppError {
    AppError::not_found("API route not found.")
}

pub fn router(context: &Context, listen: SocketAddr, ffmpeg_dir: &Path, torrent_port: Option<u16>) -> AppResult<(Router, Torrents)> {
    let profiles = Profiles::open(context)?;
    let auth = Auth {
        profiles: profiles.clone(),
        tokens: context.tokens.clone(),
    };
    let artwork = Artwork::open(context)?;
    let catalog = Catalog::open(context, artwork.clone())?;
    let library = Library::open(context, catalog.clone())?;
    let torrents = Torrents::open(context, Arc::new(CatalogTitles::new(catalog.clone(), context.db.clone())), torrent_port)?;
    let sources = Arc::new(TorrentSources::new(torrents.clone(), listen));
    let sync = SyncService::open(context, listen)?.with_profile_mutation_hook(Arc::new({
        let profiles = profiles.clone();
        move || Box::new(profiles.begin_all_mutation())
    }));
    let pause_state = PauseAllState {
        torrents: torrents.clone(),
        sync: sync.clone(),
    };
    let signed_in = Router::new()
        .merge(crate::maintenance::router(torrents.clone()))
        .merge(watchit_torrents::router(torrents.clone()))
        .merge(watchit_playback::router(Playback::open(context, sources, ffmpeg_dir)?))
        .merge(watchit_artwork::status_router(artwork.clone()))
        .merge(watchit_catalog::router(catalog.with_personal(Arc::new(library.clone()))))
        .merge(watchit_library::router(library))
        .merge(watchit_party::router(Party::open(context)))
        .merge(watchit_remote::router(Remote::new(listen)))
        .merge(watchit_sync::router(sync.clone()))
        .merge(crate::about::router())
        .layer(middleware::from_fn(require_viewer));
    let router = Router::new()
        .merge(watchit_profiles::router(profiles))
        .merge(watchit_artwork::router(artwork))
        .merge(watchit_sync::peer_router(sync))
        .route("/api/transfers/pause-all", post(pause_all_transfers).with_state(pause_state))
        .merge(signed_in)
        .route("/api", any(not_found))
        .route("/api/{*path}", any(not_found))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(middleware::from_fn_with_state(auth, authenticate))
        .layer(middleware::from_fn(reject_cross_origin_writes));
    Ok((router, torrents))
}
