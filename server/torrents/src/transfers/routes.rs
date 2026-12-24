use std::convert::Infallible;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD as BASE64_URL};
use bytes::Bytes;
use futures::{Stream, StreamExt, future};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use ts_rs::TS;
use watchit_core::{AppError, AppResult, JsonBody, Viewer};

use super::control::Change;
use super::model::{Kind, Transfer};
use super::prebuffer::PrebufferStatus;
use super::record::{Choice, Pick};
use super::storage::{BudgetCheckRequest, PinStatus, StorageCleanResult, StorageSummary};
use super::{SeasonRequest, TransferEvent};
use crate::bandwidth::SpeedStatus;
use crate::locations::Disk;
use crate::quality::QualityProfile;
use crate::queue::BudgetCheck;
use crate::service::Torrents;
use crate::title_id::TitleId;

#[derive(Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct TransferList {
    transfers: Vec<Transfer>,
    disks: Vec<Disk>,
    speed: SpeedStatus,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct AddMagnetRequest {
    #[serde(default)]
    #[ts(optional)]
    pub magnet: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub torrent_base64: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub title_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub kind: Option<Kind>,
    #[serde(default)]
    #[ts(optional)]
    pub notify_when_ready: Option<bool>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct NewTransfer {
    info_hash: String,
    file_indexes: Option<Vec<usize>>,
    title_id: String,
    kind: Kind,
    #[serde(default)]
    #[ts(optional)]
    stream_lease: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    replaces: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    notify_when_ready: Option<bool>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct SeasonDownload {
    series_id: String,
    season: u32,
    #[serde(default)]
    #[ts(optional)]
    replaces: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    info_hash: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    notify_when_ready: Option<bool>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct TransferPatch {
    #[serde(default)]
    #[ts(optional)]
    paused: Option<bool>,
    #[serde(default)]
    #[ts(optional, type = "'download'")]
    kind: Option<Kind>,
    #[serde(default)]
    #[ts(optional)]
    notify_when_ready: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    queue_position: Option<u32>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct PrebufferRequest {
    title_id: String,
    #[serde(default)]
    #[ts(optional)]
    profile: Option<QualityProfile>,
}

#[derive(Deserialize)]
pub struct StreamLease {
    stream_lease: String,
}

fn validate_lease(token: &str) -> AppResult<()> {
    if token.trim().is_empty() || token.len() > 128 {
        return Err(AppError::bad_request("Invalid stream lease."));
    }
    Ok(())
}

pub async fn hold_stream(State(torrents): State<Torrents>, Path(id): Path<String>, JsonBody(body): JsonBody<StreamLease>) -> AppResult<StatusCode> {
    validate_lease(&body.stream_lease)?;
    torrents.transfers().await?.hold_stream(&id, body.stream_lease, super::now()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct DeleteQuery {
    #[serde(default)]
    delete_files: bool,
    stream_lease: Option<String>,
}

pub async fn list(State(torrents): State<Torrents>) -> AppResult<Json<TransferList>> {
    let transfers = torrents.transfers().await?;
    Ok(Json(TransferList {
        transfers: transfers.all(),
        disks: transfers.disks(),
        speed: transfers.bandwidth.status(),
    }))
}

pub async fn create(State(torrents): State<Torrents>, JsonBody(body): JsonBody<NewTransfer>) -> AppResult<Json<Transfer>> {
    let title = TitleId::parse(&body.title_id)?.to_string();
    if body.file_indexes.as_ref().is_some_and(Vec::is_empty) {
        return Err(AppError::bad_request("Pick at least one file, or send null for the whole torrent."));
    }
    if body.replaces.is_some() && body.kind != Kind::Download {
        return Err(AppError::bad_request("Only a download can replace another download."));
    }
    let fallback = match body.kind {
        Kind::Stream => Choice::Main,
        Kind::Download => Choice::All,
    };
    let pick = Pick::files_or(&title, body.file_indexes, fallback);
    let transfers = torrents.transfers().await?;
    if let Some(lease) = body.stream_lease {
        validate_lease(&lease)?;
        if body.kind != Kind::Stream {
            return Err(AppError::bad_request("Invalid stream lease."));
        }
        return transfers.acquire_stream(&body.info_hash, pick, lease, body.notify_when_ready.unwrap_or(false)).await.map(Json);
    }
    let original = transfers.replacement_origin(body.replaces.as_deref(), &title)?;
    let added = transfers.add(&body.info_hash, pick, body.kind, body.notify_when_ready.unwrap_or(false)).await?;
    transfers.register_replacement(original, std::slice::from_ref(&added)).await?;
    Ok(Json(added))
}

fn is_raw_torrent(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .is_some_and(|mime| mime == "application/x-bittorrent" || mime == "application/octet-stream")
}

fn decode_base64_torrent(encoded: &str) -> AppResult<Bytes> {
    let trimmed = encoded.trim();
    BASE64_STD
        .decode(trimmed)
        .or_else(|_| BASE64_URL.decode(trimmed))
        .map(Bytes::from)
        .map_err(|_| AppError::bad_request("Invalid base64 torrent payload."))
}

pub async fn add_magnet(State(torrents): State<Torrents>, headers: HeaderMap, body: Bytes) -> AppResult<Json<Transfer>> {
    if body.is_empty() {
        return Err(AppError::bad_request("Request body is empty."));
    }
    let transfers = torrents.transfers().await?;
    if is_raw_torrent(&headers) {
        return transfers.add_torrent_bytes(body, None, Kind::Download, false).await.map(Json);
    }
    let request: AddMagnetRequest =
        serde_json::from_slice(&body).map_err(|error| AppError::bad_request(format!("Invalid magnet request: {error}")))?;
    let title_id = match request.title_id {
        Some(raw) => Some(TitleId::parse(&raw)?.to_string()),
        None => None,
    };
    let kind = request.kind.unwrap_or(Kind::Download);
    let notify = request.notify_when_ready.unwrap_or(false);
    if let Some(magnet) = request.magnet.filter(|value| !value.trim().is_empty()) {
        return transfers.add_magnet(&magnet, title_id, kind, notify).await.map(Json);
    }
    if let Some(encoded) = request.torrent_base64.filter(|value| !value.trim().is_empty()) {
        let raw = decode_base64_torrent(&encoded)?;
        return transfers.add_torrent_bytes(raw, title_id, kind, notify).await.map(Json);
    }
    Err(AppError::bad_request("Provide a magnet link or torrent_base64 payload."))
}

pub async fn season(State(torrents): State<Torrents>, viewer: Viewer, JsonBody(body): JsonBody<SeasonDownload>) -> AppResult<Json<Vec<Transfer>>> {
    let quality = torrents.quality(viewer.profile).await?;
    let transfers = torrents.transfers().await?;
    let original = transfers.replacement_origin(body.replaces.as_deref(), &body.series_id)?;
    let request = SeasonRequest {
        series: body.series_id,
        season: body.season,
        info_hash: body.info_hash,
        notify_when_ready: body.notify_when_ready.unwrap_or(false),
    };
    let added = transfers.add_season(request, &quality, body.replaces.as_deref()).await?;
    transfers.register_replacement(original, &added).await?;
    Ok(Json(added))
}

pub async fn update(State(torrents): State<Torrents>, Path(id): Path<String>, JsonBody(body): JsonBody<TransferPatch>) -> AppResult<Json<Transfer>> {
    if body.kind == Some(Kind::Stream) {
        return Err(AppError::bad_request("A transfer can only be changed into a download."));
    }
    let transfers = torrents.transfers().await?;
    transfers
        .change(
            &id,
            Change {
                paused: body.paused,
                kind: body.kind,
                queue_position: body.queue_position,
                notify_when_ready: body.notify_when_ready,
            },
        )
        .await
        .map(Json)
}

pub async fn remove(State(torrents): State<Torrents>, Path(id): Path<String>, Query(query): Query<DeleteQuery>) -> AppResult<StatusCode> {
    let transfers = torrents.transfers().await?;
    tokio::spawn(async move {
        match query.stream_lease {
            Some(lease) => transfers.release_stream(&id, &lease).await,
            None => transfers.remove(&id, query.delete_files).await,
        }
    }).await.map_err(AppError::internal)??;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn start_prebuffer(
    State(torrents): State<Torrents>,
    viewer: Viewer,
    JsonBody(body): JsonBody<PrebufferRequest>,
) -> AppResult<Json<PrebufferStatus>> {
    let quality = torrents.quality(viewer.profile).await?;
    let quality = match body.profile {
        Some(profile) => quality.with_profile(profile),
        None => quality,
    };
    let transfers = torrents.transfers().await?;
    transfers.start_prebuffer(&body.title_id, quality).await.map(Json)
}

pub async fn prebuffer_status(State(torrents): State<Torrents>, Path(title_id): Path<String>) -> AppResult<Json<PrebufferStatus>> {
    let transfers = torrents.transfers().await?;
    transfers.prebuffer_status(&title_id).map(Json)
}

pub async fn cancel_prebuffer(State(torrents): State<Torrents>, Path(title_id): Path<String>) -> AppResult<StatusCode> {
    let transfers = torrents.transfers().await?;
    transfers.cancel_prebuffer(&title_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn clear_prebuffers(State(torrents): State<Torrents>) -> AppResult<StatusCode> {
    let transfers = torrents.transfers().await?;
    transfers.clear_prebuffers().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn pin(State(torrents): State<Torrents>, Path(hash): Path<String>) -> AppResult<Json<PinStatus>> {
    let transfers = torrents.transfers().await?;
    transfers.set_pinned(&hash, true).await.map(Json)
}

pub async fn unpin(State(torrents): State<Torrents>, Path(hash): Path<String>) -> AppResult<Json<PinStatus>> {
    let transfers = torrents.transfers().await?;
    transfers.set_pinned(&hash, false).await.map(Json)
}

pub async fn storage(State(torrents): State<Torrents>) -> AppResult<Json<StorageSummary>> {
    let transfers = torrents.transfers().await?;
    Ok(Json(transfers.storage_summary().await))
}

pub async fn clean_storage(State(torrents): State<Torrents>) -> AppResult<Json<StorageCleanResult>> {
    let transfers = torrents.transfers().await?;
    tokio::spawn(async move { transfers.clean_storage().await }).await.map_err(AppError::internal)?.map(Json)
}

pub async fn check_storage_budget(
    State(torrents): State<Torrents>,
    JsonBody(body): JsonBody<BudgetCheckRequest>,
) -> AppResult<Json<BudgetCheck>> {
    let transfers = torrents.transfers().await?;
    transfers.check_storage_budget(body).map(Json)
}

fn sse_event(event: TransferEvent) -> Option<Event> {
    match event {
        TransferEvent::Changed(transfer) => Event::default().event("transfer").json_data(transfer).ok(),
        TransferEvent::Removed { id } => Event::default().event("removed").json_data(json!({ "id": id })).ok(),
        TransferEvent::Ready(notice) => Event::default().event("ready").json_data(notice).ok(),
        TransferEvent::Speed(status) => Event::default().event("speed").json_data(status).ok(),
    }
}

fn live_sse_event(item: Result<TransferEvent, BroadcastStreamRecvError>) -> Option<Event> {
    match item {
        Ok(event) => sse_event(event),
        Err(BroadcastStreamRecvError::Lagged(skipped)) => Event::default().event("resync").json_data(json!({ "skipped": skipped })).ok(),
    }
}

fn events_stream(
    current: Vec<TransferEvent>,
    receiver: broadcast::Receiver<TransferEvent>,
    stopping: impl std::future::Future<Output = ()>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let initial = futures::stream::iter(current).filter_map(|event| future::ready(sse_event(event)));
    let live = BroadcastStream::new(receiver).filter_map(|item| future::ready(live_sse_event(item)));
    initial.chain(live).map(Ok).take_until(stopping)
}

pub async fn events(State(torrents): State<Torrents>) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let transfers = torrents.transfers().await?;
    let stopping = torrents.stopping();
    let receiver = transfers.subscribe();
    let speed = TransferEvent::Speed(transfers.bandwidth.status());
    let current: Vec<TransferEvent> = transfers
        .all()
        .into_iter()
        .map(|transfer| TransferEvent::Changed(Box::new(transfer)))
        .chain([speed])
        .collect();
    let stream = events_stream(current, receiver, stopping);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::response::IntoResponse;

    use super::*;

    #[tokio::test]
    async fn emits_resync_event_when_broadcast_receiver_lags() {
        let (sender, receiver) = broadcast::channel(2);
        let _ = sender.send(TransferEvent::Removed { id: "tr-1".into() });
        let _ = sender.send(TransferEvent::Removed { id: "tr-2".into() });
        let _ = sender.send(TransferEvent::Removed { id: "tr-3".into() });
        let _ = sender.send(TransferEvent::Removed { id: "tr-4".into() });
        drop(sender);

        let response = Sse::new(events_stream(Vec::new(), receiver, future::pending::<()>())).into_response();
        let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        let text = std::str::from_utf8(&body).unwrap();

        assert!(text.contains("event: resync\ndata: {\"skipped\":2}\n\n"), "unexpected SSE body: {text}");
        assert!(text.contains("event: removed\ndata: {\"id\":\"tr-3\"}\n\n"), "unexpected SSE body: {text}");
        assert!(text.contains("event: removed\ndata: {\"id\":\"tr-4\"}\n\n"), "unexpected SSE body: {text}");
    }
}
