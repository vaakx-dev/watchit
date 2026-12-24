mod avatar;
mod cache;
mod clock;
mod pin;
mod profile;
mod session;
mod show_prefs;
mod target;

use std::time::Instant;

use axum::Router;
use axum::routing::{get, patch, post};
use ts_rs::{Config, ExportError, TS};
use watchit_core::{AppResult, Context, Db, Viewer};

use cache::{LookupResult, ViewerCache};
pub use cache::MutationGuard;

use pin::PinChange;
use profile::{Profile, ProfilePatch};
use session::{ProfileSession, SessionState};
use show_prefs::{ShowPreferences, ShowPreferencesPatch};

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub struct Profiles {
    db: Db,
    cache: ViewerCache,
}

impl Profiles {
    pub fn open(context: &Context) -> AppResult<Self> {
        let tables = [profile::TABLE, pin::TABLES, session::TABLE, avatar::TABLE, show_prefs::TABLE].concat();
        context.db.run_blocking(|conn| {
            conn.execute_batch(&tables)?;
            profile::migrate(conn)
        })?;
        Ok(Self {
            db: context.db.clone(),
            cache: ViewerCache::new(),
        })
    }

    pub async fn session_viewer(&self, token: &str) -> AppResult<Option<Viewer>> {
        if token.is_empty() {
            return Ok(None);
        }
        let digest = session::token_digest(token);
        let now = Instant::now();
        let generation = match self.cache.lookup_session(&digest, now) {
            LookupResult::Hit(viewer) => return Ok(Some(viewer)),
            LookupResult::Miss { generation } => generation,
        };
        let viewer = self.db.run(move |conn| session::viewer_by_digest(conn, &digest)).await?;
        if let Some(viewer) = viewer {
            self.cache.store_session(digest, viewer, generation, now);
        }
        Ok(viewer)
    }

    pub async fn viewer(&self, profile: i64) -> AppResult<Option<Viewer>> {
        let now = Instant::now();
        let generation = match self.cache.lookup_profile(profile, now) {
            LookupResult::Hit(viewer) => return Ok(Some(viewer)),
            LookupResult::Miss { generation } => generation,
        };
        let viewer = self.db.run(move |conn| profile::viewer(conn, profile)).await?;
        if let Some(viewer) = viewer {
            self.cache.store_profile(profile, viewer, generation, now);
        }
        Ok(viewer)
    }

    pub fn begin_all_mutation(&self) -> MutationGuard {
        self.cache.begin_all_mutation()
    }

    pub fn invalidate_profile(&self, profile: i64) {
        self.cache.invalidate_profile(profile);
    }

    pub fn invalidate_all(&self) {
        self.cache.invalidate_all();
    }
}

pub fn router(profiles: Profiles) -> Router {
    Router::new()
        .route("/api/session", get(session::current).delete(session::sign_out))
        .route("/api/profiles", get(profile::list).post(profile::create))
        .route("/api/profiles/{id}", patch(profile::update).delete(profile::delete))
        .route("/api/profiles/{id}/session", post(session::sign_in))
        .route("/api/profiles/{id}/pin", patch(pin::change))
        .route("/api/profiles/{id}/avatar", get(avatar::show).put(avatar::upload).delete(avatar::remove))
        .route("/api/profiles/{id}/avatar/shuffle", post(avatar::shuffle))
        .route("/api/profiles/show-prefs/{series_id}", get(show_prefs::show).patch(show_prefs::update))
        .with_state(profiles)
}

pub fn export_types(config: &Config) -> Result<(), ExportError> {
    Profile::export_all(config)?;
    ProfilePatch::export_all(config)?;
    PinChange::export_all(config)?;
    ProfileSession::export_all(config)?;
    SessionState::export_all(config)?;
    ShowPreferences::export_all(config)?;
    ShowPreferencesPatch::export_all(config)
}
