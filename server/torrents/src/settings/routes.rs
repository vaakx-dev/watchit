use axum::Json;
use axum::extract::State;
use watchit_core::{AppResult, JsonBody, Viewer};

use super::Settings;
use crate::locations::require_admin_for_folders;
use crate::service::Torrents;

pub async fn show(State(torrents): State<Torrents>) -> AppResult<Json<Settings>> {
    Ok(Json(torrents.transfers().await?.settings()))
}

pub async fn update(
    State(torrents): State<Torrents>,
    viewer: Viewer,
    JsonBody(patch): JsonBody<serde_json::Map<String, serde_json::Value>>,
) -> AppResult<Json<Settings>> {
    let transfers = torrents.transfers().await?;
    transfers
        .change_settings(
            move |current| {
                let settings = current.patched(patch)?;
                require_admin_for_folders(&viewer, current, &settings)?;
                Ok(settings)
            },
            |_| Ok(()),
        )
        .await
        .map(Json)
}
