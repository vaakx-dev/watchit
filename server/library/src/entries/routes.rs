use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use watchit_core::{AppResult, JsonBody, Viewer, effective_region, json_cached};

use super::store;
use super::types::{LibrarySnapshot, PersonalPatch};
use crate::Library;
use crate::ids::TitleId;

pub async fn snapshot(State(library): State<Library>, viewer: Viewer, headers: HeaderMap) -> AppResult<Response> {
    let reader = library.clone();
    let region = effective_region(viewer, &headers);
    let snapshot = library
        .db
        .run(move |conn| {
            reader.request_missing(conn, viewer.profile)?;
            reader.snapshot_from(conn, viewer.profile, region)
        })
        .await?;
    json_cached(&headers, &snapshot)
}

pub async fn update(
    State(library): State<Library>,
    viewer: Viewer,
    headers: HeaderMap,
    TitleId(id): TitleId,
    JsonBody(patch): JsonBody<PersonalPatch>,
) -> AppResult<Json<LibrarySnapshot>> {
    let region = effective_region(viewer, &headers);
    let title = library.title(&id).await?;
    library
        .db
        .run(move |conn| store::apply(conn, viewer.profile, &id, &title, &patch))
        .await?;
    library.snapshot(viewer.profile, region).await.map(Json)
}
