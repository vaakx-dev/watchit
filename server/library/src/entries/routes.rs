use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use watchit_core::{AppResult, JsonBody, Viewer, json_cached};

use super::store;
use super::types::{LibrarySnapshot, PersonalPatch};
use crate::Library;
use crate::ids::TitleId;

pub async fn snapshot(State(library): State<Library>, viewer: Viewer, headers: HeaderMap) -> AppResult<Response> {
    let reader = library.clone();
    let snapshot = library
        .db
        .run(move |conn| {
            reader.request_missing(conn, viewer.profile)?;
            reader.snapshot_from(conn, viewer.profile)
        })
        .await?;
    json_cached(&headers, &snapshot)
}

pub async fn update(
    State(library): State<Library>,
    viewer: Viewer,
    TitleId(id): TitleId,
    JsonBody(patch): JsonBody<PersonalPatch>,
) -> AppResult<Json<LibrarySnapshot>> {
    let title = library.title(&id).await?;
    library
        .db
        .run(move |conn| store::apply(conn, viewer.profile, &id, &title, &patch))
        .await?;
    library.snapshot(viewer.profile).await.map(Json)
}
