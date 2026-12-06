mod routes;
pub(crate) mod store;
pub(crate) mod types;

pub use routes::{show, update};
pub use store::TABLE;
pub use types::{ShowPreferences, ShowPreferencesPatch};
