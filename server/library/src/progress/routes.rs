use axum::Json;
use axum::extract::State;
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_catalog::SavedPosition;
use watchit_core::{AppError, AppResult, JsonBody, Viewer};

use super::rules::{Outcome, classify};
use super::store;
use crate::Library;
use crate::entries::{self, PersonalEntry, PersonalPatch};
use crate::ids::{TitleId, title_id};
use crate::status::Status;
use crate::titles::TitleRef;

const LONGEST_SECONDS: f64 = 7.0 * 86_400.0;

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "library/")]
pub struct Reading {
    pub position_seconds: f64,
    pub duration_seconds: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "library/")]
pub struct EpisodeProgressSnapshot {
    pub id: String,
    pub position_seconds: f64,
    pub duration_seconds: f64,
}

#[derive(Serialize, TS)]
#[ts(export_to = "library/")]
pub struct ProgressSaved {
    pub resume: Option<SavedPosition>,
    pub entry: PersonalEntry,
}

#[derive(Serialize, TS)]
#[ts(export_to = "library/")]
pub struct ProgressDismissed {
    pub resume: Option<SavedPosition>,
    pub entry: PersonalEntry,
    pub previous_resume: Option<SavedPosition>,
    pub previous_status: Option<Status>,
    pub previous_episode_progress: Vec<EpisodeProgressSnapshot>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "library/")]
pub struct ProgressRestore {
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<Status>,
    #[serde(default)]
    #[ts(optional)]
    pub resume: Option<Reading>,
    #[serde(default)]
    #[ts(optional)]
    pub episode_progress: Option<Vec<EpisodeProgressSnapshot>>,
}

fn check_reading(position: f64, duration: f64) -> AppResult<(f64, f64)> {
    if !duration.is_finite() || duration <= 0.0 || duration > LONGEST_SECONDS {
        return Err(AppError::bad_request("duration_seconds must be a positive number of seconds."));
    }
    if !position.is_finite() || position < 0.0 {
        return Err(AppError::bad_request("position_seconds must be zero or more."));
    }
    Ok((position.min(duration), duration))
}

impl Reading {
    fn checked(&self) -> AppResult<(f64, f64)> {
        check_reading(self.position_seconds, self.duration_seconds)
    }
}

pub(super) fn dismiss_continue_watching(conn: &mut Connection, profile: i64, id: &str) -> AppResult<ProgressDismissed> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous_resume = store::get(&tx, profile, id)?;
    let previous_episode_progress: Vec<EpisodeProgressSnapshot> = if !id.contains(':') {
        store::list_series_episodes(&tx, profile, id)?
            .into_iter()
            .map(|(episode_id, saved)| EpisodeProgressSnapshot {
                id: episode_id,
                position_seconds: saved.position_seconds,
                duration_seconds: saved.duration_seconds,
            })
            .collect()
    } else {
        Vec::new()
    };

    store::forget(&tx, profile, id)?;
    if !id.contains(':') {
        store::forget_series_episodes(&tx, profile, id)?;
    }
    let previous_status = entries::clear_active_status(&tx, profile, id)?;
    let entry = entries::entry(&tx, profile, id)?;
    tx.commit()?;
    Ok(ProgressDismissed {
        resume: None,
        entry,
        previous_resume,
        previous_status,
        previous_episode_progress,
    })
}

pub(super) fn validate_episode_snapshots(id: &str, snapshots: &[EpisodeProgressSnapshot]) -> AppResult<Vec<(String, f64, f64)>> {
    let prefix = format!("{id}:");
    let mut episodes = Vec::with_capacity(snapshots.len());
    for snapshot in snapshots {
        let episode_id = title_id(snapshot.id.clone())?;
        if episode_id != id && !episode_id.starts_with(&prefix) {
            return Err(AppError::bad_request("Episode progress must belong to the restored title."));
        }
        let (position, duration) = check_reading(snapshot.position_seconds, snapshot.duration_seconds)?;
        episodes.push((episode_id, position, duration));
    }
    Ok(episodes)
}

pub(super) fn save_progress(
    conn: &mut Connection,
    profile: i64,
    id: &str,
    title: &TitleRef,
    position: f64,
    duration: f64,
) -> AppResult<ProgressSaved> {
    let outcome = classify(position, duration);
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut patch = PersonalPatch {
        opened: Some(true),
        ..PersonalPatch::default()
    };
    match outcome {
        Outcome::Watched => patch.status = Some(Some(Status::Watched)),
        Outcome::Resume => store::put(&tx, profile, id, position, duration)?,
        Outcome::Clear => store::forget(&tx, profile, id)?,
    }
    entries::apply_in(&tx, profile, id, title, &patch)?;
    let saved = ProgressSaved {
        resume: store::get(&tx, profile, id)?,
        entry: entries::entry(&tx, profile, id)?,
    };
    tx.commit()?;
    Ok(saved)
}

pub(super) fn restore_progress(
    conn: &mut Connection,
    profile: i64,
    id: &str,
    status: Option<Status>,
    title: Option<&TitleRef>,
    resume: Option<(f64, f64)>,
    episodes: &[(String, f64, f64)],
) -> AppResult<ProgressSaved> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let (Some(status), Some(title)) = (status, title) {
        let patch = PersonalPatch {
            status: Some(Some(status)),
            opened: Some(true),
            ..PersonalPatch::default()
        };
        entries::apply_in(&tx, profile, id, title, &patch)?;
    }
    if let Some((position, duration)) = resume {
        store::put(&tx, profile, id, position, duration)?;
    }
    for (episode_id, position, duration) in episodes {
        store::put(&tx, profile, episode_id, *position, *duration)?;
    }
    let saved = ProgressSaved {
        resume: store::get(&tx, profile, id)?,
        entry: entries::entry(&tx, profile, id)?,
    };
    tx.commit()?;
    Ok(saved)
}

pub async fn save(
    State(library): State<Library>,
    viewer: Viewer,
    TitleId(id): TitleId,
    JsonBody(reading): JsonBody<Reading>,
) -> AppResult<Json<ProgressSaved>> {
    let (position, duration) = reading.checked()?;
    let title = library.title(&id).await?;
    let saved = library
        .db
        .run(move |conn| save_progress(conn, viewer.profile, &id, &title, position, duration))
        .await?;
    Ok(Json(saved))
}

pub async fn clear(State(library): State<Library>, viewer: Viewer, TitleId(id): TitleId) -> AppResult<Json<ProgressDismissed>> {
    let dismissed = library
        .db
        .run(move |conn| dismiss_continue_watching(conn, viewer.profile, &id))
        .await?;
    Ok(Json(dismissed))
}

pub async fn restore(
    State(library): State<Library>,
    viewer: Viewer,
    TitleId(id): TitleId,
    JsonBody(body): JsonBody<ProgressRestore>,
) -> AppResult<Json<ProgressSaved>> {
    let resume = body.resume.as_ref().map(Reading::checked).transpose()?;
    let snapshots = body.episode_progress.unwrap_or_default();
    let episodes = validate_episode_snapshots(&id, &snapshots)?;
    let title = if body.status.is_some() {
        Some(library.title(&id).await?)
    } else {
        None
    };
    let status = body.status;
    let saved = library
        .db
        .run(move |conn| restore_progress(conn, viewer.profile, &id, status, title.as_ref(), resume, &episodes))
        .await?;
    Ok(Json(saved))
}
