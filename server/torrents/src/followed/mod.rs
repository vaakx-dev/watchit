pub mod routes;
pub mod store;
pub mod sync;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::quality::QualityProfile;

pub const DEFAULT_AHEAD_COUNT: u32 = 2;
pub const MIN_AHEAD_COUNT: u32 = 1;
pub const MAX_AHEAD_COUNT: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "torrents/")]
pub struct FollowedShow {
    pub series_id: String,
    pub ahead_count: u32,
    pub quality_profile: Option<QualityProfile>,
    pub created_at: i64,
}

pub fn clamp_ahead_count(count: u32) -> u32 {
    count.clamp(MIN_AHEAD_COUNT, MAX_AHEAD_COUNT)
}
