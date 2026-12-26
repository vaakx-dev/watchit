use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use tokio_util::io::ReaderStream;
use watchit_core::{AppError, AppResult, JsonBody, Viewer};

use crate::api::{CreateSession, PlaybackSession};
use crate::hls::{INIT_NAME, open_media, segment_index};
use crate::opensubtitles::RemoteSubtitlesResponse;
use crate::segments::SkipSegmentsResponse;
use crate::service::{Playback, SubtitleFormat, SubtitlePayload};

const STREAM_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
struct SegmentsQuery {
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct ExternalSubtitleFetchQuery {
    url: String,
}

pub fn router(playback: Arc<Playback>) -> Router {
    Router::new()
        .route("/api/playback/sessions", post(create))
        .route("/api/playback/sessions/{id}", delete(remove))
        .route("/api/playback/sessions/{id}/hls/main.m3u8", get(playlist))
        .route(&format!("/api/playback/sessions/{{id}}/hls/{INIT_NAME}"), get(init))
        .route("/api/playback/sessions/{id}/hls/{segment}", get(segment))
        .route("/api/playback/sessions/{id}/subtitles/{track}", get(subtitle))
        .route("/api/playback/segments/{title_id}", get(segments))
        .route("/api/playback/subtitles/external/fetch", get(fetch_external_subtitle))
        .route("/api/playback/subtitles/external/{title_id}", get(list_external_subtitles))
        .with_state(playback)
}

async fn create(
    State(playback): State<Arc<Playback>>,
    viewer: Viewer,
    JsonBody(request): JsonBody<CreateSession>,
) -> AppResult<Json<PlaybackSession>> {
    playback.create(&viewer, request).await.map(Json)
}

async fn remove(State(playback): State<Arc<Playback>>, viewer: Viewer, UrlPath(id): UrlPath<String>) -> AppResult<StatusCode> {
    playback.delete(&viewer, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn playlist(State(playback): State<Arc<Playback>>, UrlPath(id): UrlPath<String>) -> AppResult<Response> {
    let body = playback.playlist(&id)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response())
}

async fn init(State(playback): State<Arc<Playback>>, UrlPath(id): UrlPath<String>) -> AppResult<Response> {
    let body = playback.init(&id).await?;
    Ok(([(header::CONTENT_TYPE, "video/mp4"), (header::CACHE_CONTROL, "no-cache")], body).into_response())
}

async fn segment(State(playback): State<Arc<Playback>>, UrlPath((id, segment)): UrlPath<(String, String)>) -> AppResult<Response> {
    let index = segment_index(&segment).ok_or_else(|| AppError::not_found("Not found."))?;
    let path = playback.segment(&id, index).await?;
    let (file, length) = open_media(&path).await.map_err(AppError::internal)?;
    Ok(stream_response(file, length, "video/mp4"))
}

async fn subtitle(State(playback): State<Arc<Playback>>, UrlPath((id, track)): UrlPath<(String, String)>) -> AppResult<Response> {
    let (stream, format) = parse_subtitle_track(&track)?;
    match playback.subtitle(&id, stream, format).await? {
        SubtitlePayload::File { path, content_type } => file_response(&path, content_type).await,
        SubtitlePayload::Bytes { body, content_type } => Ok(bytes_response(body, content_type)),
    }
}

async fn segments(
    State(playback): State<Arc<Playback>>,
    UrlPath(title_id): UrlPath<String>,
    Query(query): Query<SegmentsQuery>,
) -> AppResult<Json<SkipSegmentsResponse>> {
    playback.segments(&title_id, query.session_id.as_deref()).await.map(Json)
}

async fn list_external_subtitles(
    State(playback): State<Arc<Playback>>,
    viewer: Viewer,
    UrlPath(title_id): UrlPath<String>,
) -> AppResult<Json<RemoteSubtitlesResponse>> {
    playback.external_subtitles_list(&viewer, &title_id).await.map(Json)
}

async fn fetch_external_subtitle(
    State(playback): State<Arc<Playback>>,
    Query(query): Query<ExternalSubtitleFetchQuery>,
) -> AppResult<Response> {
    let body = playback.fetch_external_subtitle(&query.url).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=1800"),
        ],
        body,
    )
        .into_response())
}

fn parse_subtitle_track(name: &str) -> AppResult<(u32, SubtitleFormat)> {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return Err(AppError::not_found("Not found."));
    };
    let stream = stem.parse().map_err(|_| AppError::not_found("Not found."))?;
    let format = match extension {
        "vtt" => SubtitleFormat::Vtt,
        "srt" => SubtitleFormat::Srt,
        "ass" => SubtitleFormat::Ass,
        "ssa" => SubtitleFormat::Ssa,
        _ => return Err(AppError::not_found("Not found.")),
    };
    Ok((stream, format))
}

fn bytes_response(body: Vec<u8>, content_type: &'static str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, content_type.to_owned()),
        (header::CONTENT_LENGTH, body.len().to_string()),
        (header::CACHE_CONTROL, "no-cache".to_owned()),
    ];
    (headers, body).into_response()
}

async fn file_response(path: &Path, content_type: &'static str) -> AppResult<Response> {
    let file = tokio::fs::File::open(path).await.map_err(AppError::internal)?;
    let length = file.metadata().await.map_err(AppError::internal)?.len();
    Ok(stream_response(file, length, content_type))
}

fn stream_response(file: tokio::fs::File, length: u64, content_type: &'static str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, content_type.to_owned()),
        (header::CONTENT_LENGTH, length.to_string()),
        (header::CACHE_CONTROL, "no-cache".to_owned()),
    ];
    let capacity = usize::try_from(length).unwrap_or(STREAM_CHUNK_BYTES).clamp(1, STREAM_CHUNK_BYTES);
    (headers, Body::from_stream(ReaderStream::with_capacity(file, capacity))).into_response()
}
