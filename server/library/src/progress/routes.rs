use axum::Json;
use axum::extract::State;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_catalog::SavedPosition;
use watchit_core::{AppError, AppResult, JsonBody, Viewer};

use super::rules::{Outcome, classify};
use super::store;
use crate::Library;
use crate::entries::{self, PersonalEntry, PersonalPatch};
use crate::ids::TitleId;
use crate::status::Status;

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

pub fn dismiss_continue_watching(conn: &mut Connection, profile: i64, id: &str) -> AppResult<ProgressDismissed> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous_resume = store::get(&tx, profile, id)?;
    let previous_status: Option<Status> = tx
        .prepare_cached("SELECT status FROM library_entries WHERE profile_id = ?1 AND id = ?2")?
        .query_row(params![profile, id], |row| row.get(0))
        .optional()?
        .flatten();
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
    if matches!(previous_status, Some(Status::Watching | Status::Paused)) {
        tx.prepare_cached("UPDATE library_entries SET status = NULL WHERE profile_id = ?1 AND id = ?2")?
            .execute(params![profile, id])?;
        tx.prepare_cached("DELETE FROM library_status_times WHERE profile_id = ?1 AND id = ?2")?
            .execute(params![profile, id])?;
        entries::drop_empty_entry(&tx, profile, id)?;
    }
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

pub async fn save(
    State(library): State<Library>,
    viewer: Viewer,
    TitleId(id): TitleId,
    JsonBody(reading): JsonBody<Reading>,
) -> AppResult<Json<ProgressSaved>> {
    let (position, duration) = reading.checked()?;
    let title = library.title(&id).await?;
    let outcome = classify(position, duration);
    let saved = library
        .db
        .run(move |conn| {
            let mut patch = PersonalPatch {
                opened: Some(true),
                ..PersonalPatch::default()
            };
            match outcome {
                Outcome::Watched => patch.status = Some(Some(Status::Watched)),
                Outcome::Resume => store::put(conn, viewer.profile, &id, position, duration)?,
                Outcome::Clear => store::forget(conn, viewer.profile, &id)?,
            }
            entries::apply(conn, viewer.profile, &id, &title, &patch)?;
            Ok(ProgressSaved {
                resume: store::get(conn, viewer.profile, &id)?,
                entry: entries::entry(conn, viewer.profile, &id)?,
            })
        })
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

pub async fn dismiss(State(library): State<Library>, viewer: Viewer, TitleId(id): TitleId) -> AppResult<Json<ProgressDismissed>> {
    clear(State(library), viewer, TitleId(id)).await
}

pub async fn restore(
    State(library): State<Library>,
    viewer: Viewer,
    TitleId(id): TitleId,
    JsonBody(body): JsonBody<ProgressRestore>,
) -> AppResult<Json<ProgressSaved>> {
    let resume = body.resume.as_ref().map(Reading::checked).transpose()?;
    let snapshots = body.episode_progress.unwrap_or_default();
    let mut episodes = Vec::with_capacity(snapshots.len());
    for snapshot in &snapshots {
        let (position, duration) = check_reading(snapshot.position_seconds, snapshot.duration_seconds)?;
        episodes.push((snapshot.id.clone(), position, duration));
    }
    let title = if body.status.is_some() {
        Some(library.title(&id).await?)
    } else {
        None
    };
    let status = body.status;
    let saved = library
        .db
        .run(move |conn| {
            if let (Some(status), Some(title)) = (status, title) {
                let patch = PersonalPatch {
                    status: Some(Some(status)),
                    opened: Some(true),
                    ..PersonalPatch::default()
                };
                entries::apply(conn, viewer.profile, &id, &title, &patch)?;
            }
            if let Some((position, duration)) = resume {
                store::put(conn, viewer.profile, &id, position, duration)?;
            }
            for (episode_id, position, duration) in episodes {
                store::put(conn, viewer.profile, &episode_id, position, duration)?;
            }
            Ok(ProgressSaved {
                resume: store::get(conn, viewer.profile, &id)?,
                entry: entries::entry(conn, viewer.profile, &id)?,
            })
        })
        .await?;
    Ok(Json(saved))
}
