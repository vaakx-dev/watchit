mod bandwidth;
mod engine;
mod followed;
mod library;
mod locations;
mod media;
mod notify;
mod quality;
mod queue;
mod readiness;
mod release;
mod search;
mod service;
mod settings;
mod title_id;
mod titles;
mod transfers;

use axum::Router;
use axum::routing::{get, patch, post, put};
use ts_rs::{Config, ExportError, TS};

pub use media::{MediaSource, TorrentFile};
pub use service::{Torrents, configured_listen_port};
pub use transfers::notification::{DownloadAction, DownloadStatus};
pub use settings::Settings;
pub use titles::{TitleName, Titles};

pub fn router(torrents: Torrents) -> Router {
    Router::new()
        .route("/api/torrents/search", get(search::routes::search))
        .route("/api/torrents/quality", get(quality::routes::show).patch(quality::routes::update))
        .route("/api/torrents/settings", get(settings::routes::show).patch(settings::routes::update))
        .route("/api/torrents/followed", get(followed::routes::list))
        .route(
            "/api/torrents/followed/{series_id}",
            put(followed::routes::upsert).delete(followed::routes::remove),
        )
        .route(
            "/api/torrents/transfers/{hash}/pin",
            put(transfers::routes::pin).delete(transfers::routes::unpin),
        )
        .route("/api/torrents/storage", get(transfers::routes::storage))
        .route("/api/torrents/storage/clean", post(transfers::routes::clean_storage))
        .route("/api/torrents/storage/check", post(transfers::routes::check_storage_budget))
        .route("/api/torrents/{info_hash}/{file_index}/raw", get(media::raw::raw))
        .route("/api/transfers", get(transfers::routes::list).post(transfers::routes::create))
        .route("/api/transfers/magnet", post(transfers::routes::add_magnet))
        .route("/api/transfers/events", get(transfers::routes::events))
        .route("/api/transfers/prebuffer", post(transfers::routes::start_prebuffer).delete(transfers::routes::clear_prebuffers))
        .route(
            "/api/transfers/prebuffer/{title_id}",
            get(transfers::routes::prebuffer_status).delete(transfers::routes::cancel_prebuffer),
        )
        .route("/api/transfers/season", post(transfers::routes::season))
        .route("/api/transfers/speed", patch(bandwidth::routes::update))
        .route("/api/transfers/{id}/lease", put(transfers::routes::hold_stream))
        .route("/api/transfers/{id}", patch(transfers::routes::update).delete(transfers::routes::remove))
        .route("/api/folders", get(locations::routes::folders))
        .route("/api/titles/{title_id}/files", get(library::routes::files))
        .with_state(torrents)
}

pub fn export_types(config: &Config) -> Result<(), ExportError> {
    search::routes::SearchResponse::export_all(config)?;
    transfers::routes::TransferList::export_all(config)?;
    transfers::routes::NewTransfer::export_all(config)?;
    transfers::routes::AddMagnetRequest::export_all(config)?;
    transfers::routes::SeasonDownload::export_all(config)?;
    transfers::routes::TransferPatch::export_all(config)?;
    transfers::routes::PrebufferRequest::export_all(config)?;
    transfers::prebuffer::PrebufferStatus::export_all(config)?;
    transfers::storage::PinStatus::export_all(config)?;
    transfers::storage::StorageSummary::export_all(config)?;
    transfers::storage::StorageCleanResult::export_all(config)?;
    transfers::storage::BudgetCheckRequest::export_all(config)?;
    queue::BudgetCheck::export_all(config)?;
    queue::BudgetStatus::export_all(config)?;
    transfers::model::StorageBlock::export_all(config)?;
    followed::FollowedShow::export_all(config)?;
    followed::routes::FollowedShows::export_all(config)?;
    followed::routes::FollowPatch::export_all(config)?;
    notify::ReadyNotice::export_all(config)?;
    bandwidth::routes::SpeedPatch::export_all(config)?;
    settings::Settings::export_all(config)?;
    quality::Quality::export_all(config)?;
    locations::FolderListing::export_all(config)?;
    library::routes::LocalFiles::export_all(config)
}
