mod routes;
mod store;
mod types;

pub use routes::{update, watched_up_to};
pub use store::{TABLE, all};
pub use types::{SeasonPatch, SeasonWatched, SeasonWatchedUpTo, WatchedUpToRequest};
