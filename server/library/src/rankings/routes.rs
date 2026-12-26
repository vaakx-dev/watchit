use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use watchit_core::{AppResult, JsonBody, Viewer, effective_region, json_cached};

use super::store;
use super::types::{RankingMove, Rankings};
use crate::Library;
use crate::ids::{TitleId, title_id};
use crate::query::Params;

pub async fn show(State(library): State<Library>, viewer: Viewer, headers: HeaderMap, params: Params) -> AppResult<Response> {
    let kind = params.kind()?;
    let region = effective_region(viewer, &headers);
    let catalog = library.catalog.clone();
    let rankings = library
        .db
        .run(move |conn| store::rankings(conn, &catalog, viewer.profile, kind, region))
        .await?;
    json_cached(&headers, &rankings)
}

pub async fn unrated(State(library): State<Library>, viewer: Viewer, headers: HeaderMap, params: Params) -> AppResult<Response> {
    let kind = params.kind()?;
    let region = effective_region(viewer, &headers);
    let catalog = library.catalog.clone();
    let titles = library
        .db
        .run(move |conn| store::unrated(conn, &catalog, viewer.profile, kind, region))
        .await?;
    json_cached(&headers, &titles)
}

pub async fn place(
    State(library): State<Library>,
    viewer: Viewer,
    headers: HeaderMap,
    params: Params,
    TitleId(id): TitleId,
    JsonBody(body): JsonBody<RankingMove>,
) -> AppResult<Json<Rankings>> {
    let kind = params.kind()?;
    let region = effective_region(viewer, &headers);
    let before = body.before.map(title_id).transpose()?;
    let catalog = library.catalog.clone();
    let rankings = library
        .db
        .run(move |conn| {
            store::place(conn, viewer.profile, kind, &id, before.as_deref())?;
            store::rankings(conn, &catalog, viewer.profile, kind, region)
        })
        .await?;
    Ok(Json(rankings))
}
