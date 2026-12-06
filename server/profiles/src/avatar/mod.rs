mod image;
mod routes;
pub(crate) mod store;

pub use routes::{remove, show, shuffle, upload};
pub use store::TABLE;
