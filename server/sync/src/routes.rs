use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::{HeaderMap, Method};
use axum::response::Response;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Serialize;
use watchit_core::{AppError, AppResult, JsonBody, Viewer};

use crate::media::{PcDownloadProgress, PcDownloadsResponse, PcMediaResponse};
use crate::pairing::{Credential, Enrollment, PairingInfo, PingResponse};
use crate::service::{PairRequest, SyncConfigPatch, SyncService, SyncStatus};
use crate::store::PairedDevice;
use crate::transport::{ExchangeRequest, ExchangeResponse};

#[derive(Serialize)]
struct DevicesResponse {
    devices: Vec<PairedDevice>,
}

#[derive(Serialize)]
struct RevokeResponse {
    revoked: bool,
}

#[derive(Serialize)]
struct UnpairResponse {
    paired: bool,
}

async fn pairing_info(State(sync): State<SyncService>, viewer: Viewer) -> AppResult<Json<PairingInfo>> {
    viewer.require_admin()?;
    Ok(Json(sync.pairing_info().await?))
}

async fn pairing_devices(State(sync): State<SyncService>) -> AppResult<Json<DevicesResponse>> {
    Ok(Json(DevicesResponse {
        devices: sync.list_paired_devices().await?,
    }))
}

async fn revoke_device(
    State(sync): State<SyncService>,
    viewer: Viewer,
    Path(id): Path<String>,
) -> AppResult<Json<RevokeResponse>> {
    viewer.require_admin()?;
    let revoked = sync.revoke_paired_device(id).await?;
    Ok(Json(RevokeResponse { revoked }))
}

async fn ping(State(sync): State<SyncService>) -> AppResult<Json<PingResponse>> {
    Ok(Json(sync.ping().await?))
}

async fn enroll(
    State(sync): State<SyncService>,
    connect: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    JsonBody(device): JsonBody<Enrollment>,
) -> AppResult<Json<Credential>> {
    let client = connect.map(|Extension(info)| info.0.ip().to_string());
    Ok(Json(sync.enroll(&headers, device, client).await?))
}

async fn exchange(
    State(sync): State<SyncService>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<ExchangeRequest>,
) -> AppResult<Json<ExchangeResponse>> {
    Ok(Json(sync.handle_exchange(&headers, request).await?))
}

async fn pair(
    State(sync): State<SyncService>,
    viewer: Viewer,
    JsonBody(request): JsonBody<PairRequest>,
) -> AppResult<Json<SyncStatus>> {
    viewer.require_admin()?;
    Ok(Json(sync.pair(request).await?))
}

async fn unpair(State(sync): State<SyncService>, viewer: Viewer) -> AppResult<Json<UnpairResponse>> {
    viewer.require_admin()?;
    sync.unpair().await?;
    Ok(Json(UnpairResponse { paired: false }))
}

async fn status(State(sync): State<SyncService>) -> AppResult<Json<SyncStatus>> {
    Ok(Json(sync.status().await?))
}

async fn update_config(
    State(sync): State<SyncService>,
    viewer: Viewer,
    JsonBody(patch): JsonBody<SyncConfigPatch>,
) -> AppResult<Json<SyncStatus>> {
    viewer.require_admin()?;
    Ok(Json(sync.update_config(patch).await?))
}

async fn sync_now(
    State(sync): State<SyncService>,
    viewer: Option<Extension<Viewer>>,
    connect: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult<Json<SyncStatus>> {
    let loopback = connect.is_some_and(|Extension(info)| info.0.ip().is_loopback());
    if viewer.is_none() && !loopback {
        return Err(AppError::signed_out());
    }
    Ok(Json(sync.sync_now().await?))
}

async fn local_media(
    State(sync): State<SyncService>,
    headers: HeaderMap,
) -> AppResult<Json<PcMediaResponse>> {
    Ok(Json(sync.list_local_media(&headers).await?))
}

async fn local_media_file(
    State(sync): State<SyncService>,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    sync.serve_local_media_file(headers, id, method).await
}

async fn pc_media(State(sync): State<SyncService>, viewer: Viewer) -> AppResult<Json<PcMediaResponse>> {
    let mut listing = sync.proxy_pc_media().await?;
    for item in &mut listing.items {
        item.stream_url = Some(sync.stream_url(viewer.profile, &item.id));
    }
    Ok(Json(listing))
}

async fn pc_media_stream(
    State(sync): State<SyncService>,
    Path(id): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    sync.proxy_pc_media_stream(id, method, headers).await
}

async fn pc_media_download(
    State(sync): State<SyncService>,
    Path(id): Path<String>,
) -> AppResult<Json<PcDownloadProgress>> {
    Ok(Json(sync.start_pc_media_download(id).await?))
}

async fn pc_media_downloads(State(sync): State<SyncService>, viewer: Viewer) -> Json<PcDownloadsResponse> {
    let mut listing = sync.list_pc_media_downloads();
    for item in &mut listing.downloads {
        item.stream_url = Some(sync.stream_url(viewer.profile, &item.id));
    }
    Json(listing)
}

async fn delete_download(State(sync): State<SyncService>, Path(id): Path<String>) -> AppResult<Json<()>> {
    sync.delete_pc_media_download(&id)?;
    Ok(Json(()))
}

pub fn peer_router(sync: SyncService) -> Router {
    Router::new()
        .route("/api/pairing/ping", get(ping))
        .route("/api/pairing/enroll", post(enroll))
        .route("/api/sync/exchange", post(exchange))
        .route("/api/sync/now", post(sync_now))
        .route("/api/sync/media", get(local_media))
        .route("/api/sync/media/{id}/file", get(local_media_file).head(local_media_file))
        .with_state(sync)
}

pub fn router(sync: SyncService) -> Router {
    Router::new()
        .route("/api/pairing/info", get(pairing_info))
        .route("/api/pairing/devices", get(pairing_devices))
        .route("/api/pairing/devices/{id}", delete(revoke_device))
        .route("/api/sync/pair", post(pair).delete(unpair))
        .route("/api/sync/status", get(status))
        .route("/api/sync/config", patch(update_config))
        .route("/api/sync/pc-media", get(pc_media))
        .route("/api/sync/pc-media/downloads", get(pc_media_downloads))
        .route("/api/sync/pc-media/{id}/stream", get(pc_media_stream).head(pc_media_stream))
        .route("/api/sync/pc-media/{id}/download", post(pc_media_download).delete(delete_download))
        .with_state(sync)
}
