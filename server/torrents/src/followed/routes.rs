use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_core::{AppError, AppResult, JsonBody};

use super::{FollowedShow, store};
use crate::quality::QualityProfile;
use crate::service::Torrents;
use crate::title_id::TitleId;
use crate::transfers::now;

#[derive(Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct FollowedShows {
    pub shows: Vec<FollowedShow>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "torrents/")]
pub struct FollowPatch {
    #[serde(default)]
    #[ts(optional)]
    pub ahead_count: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub quality_profile: Option<QualityProfile>,
}

pub async fn list(State(torrents): State<Torrents>) -> AppResult<Json<FollowedShows>> {
    let shows = torrents.db().run(|conn| store::list(conn)).await?;
    Ok(Json(FollowedShows { shows }))
}

pub async fn upsert(
    State(torrents): State<Torrents>,
    Path(series_id): Path<String>,
    JsonBody(body): JsonBody<FollowPatch>,
) -> AppResult<Json<FollowedShow>> {
    let TitleId::Title(series) = TitleId::parse(&series_id)? else {
        return Err(AppError::bad_request("Follow requires a series id, not an episode id."));
    };
    let series_for_db = series.clone();
    let profile = body.quality_profile.map(Some);
    let show = torrents
        .db()
        .run(move |conn| store::upsert(conn, &series_for_db, body.ahead_count, profile, now()))
        .await?;
    if let Ok(transfers) = torrents.transfers().await {
        transfers.notify_followed();
    }
    Ok(Json(show))
}

pub async fn remove(State(torrents): State<Torrents>, Path(series_id): Path<String>) -> AppResult<StatusCode> {
    let TitleId::Title(series) = TitleId::parse(&series_id)? else {
        return Err(AppError::bad_request("Unfollow requires a series id, not an episode id."));
    };
    torrents.db().run(move |conn| store::remove(conn, &series)).await?;
    Ok(StatusCode::NO_CONTENT)
}
