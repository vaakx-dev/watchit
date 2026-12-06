use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use watchit_core::{AppResult, JsonBody, Viewer, json_cached};

use super::store;
use super::types::{ShowPreferences, ShowPreferencesPatch};
use crate::Profiles;

pub async fn show(
    State(profiles): State<Profiles>,
    viewer: Viewer,
    headers: HeaderMap,
    Path(series_id): Path<String>,
) -> AppResult<Response> {
    let prefs = profiles
        .db
        .run(move |conn| store::get(conn, viewer.profile, &series_id))
        .await?;
    json_cached(&headers, &prefs)
}

pub async fn update(
    State(profiles): State<Profiles>,
    viewer: Viewer,
    Path(series_id): Path<String>,
    JsonBody(patch): JsonBody<ShowPreferencesPatch>,
) -> AppResult<Json<ShowPreferences>> {
    let prefs = profiles
        .db
        .run(move |conn| store::update(conn, viewer.profile, &series_id, &patch))
        .await?;
    Ok(Json(prefs))
}
