use serde::{Deserialize, Serialize};
use ts_rs::TS;
use watchit_catalog::{SavedPosition, SeriesProgress};

use crate::entries::LibrarySnapshot;
use crate::present::present;
use crate::rating::Rating;
use crate::status::Status;

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "library/")]
pub struct SeasonPatch {
    #[serde(default, deserialize_with = "present")]
    #[ts(optional = nullable, as = "Option<Rating>")]
    pub rating: Option<Option<Rating>>,
    #[serde(default)]
    #[ts(optional)]
    pub watched: Option<bool>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "library/")]
pub struct WatchedUpToRequest {
    pub episode: u32,
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export_to = "library/")]
pub struct EpisodeWatchedState {
    pub id: String,
    pub previous_status: Option<Status>,
    pub previous_resume: Option<SavedPosition>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "library/")]
pub struct SeasonWatched {
    #[serde(flatten)]
    pub snapshot: LibrarySnapshot,
    pub progress: SeriesProgress,
}

#[derive(Serialize, TS)]
#[ts(export_to = "library/")]
pub struct SeasonWatchedUpTo {
    #[serde(flatten)]
    pub snapshot: LibrarySnapshot,
    pub progress: SeriesProgress,
    pub marked_count: usize,
    pub episode_ids: Vec<String>,
    pub previous_states: Vec<EpisodeWatchedState>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum SeasonResponse {
    Rated(LibrarySnapshot),
    Watched(Box<SeasonWatched>),
}
