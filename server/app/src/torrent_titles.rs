use async_trait::async_trait;
use rusqlite::OptionalExtension;
use watchit_catalog::Catalog;
use watchit_core::Db;
use watchit_torrents::{TitleName, Titles};

pub struct CatalogTitles {
    catalog: Catalog,
    db: Db,
}

impl CatalogTitles {
    pub fn new(catalog: Catalog, db: Db) -> Self {
        Self { catalog, db }
    }
}

fn episode_number(id: &str) -> Option<u32> {
    id.rsplit(':').next()?.parse().ok()
}

#[async_trait]
impl Titles for CatalogTitles {
    async fn runtime_minutes(&self, title_id: &str) -> Option<u32> {
        let catalog = self.catalog.clone();
        let id = title_id.to_owned();
        self.db.run(move |conn| catalog.runtime_minutes(conn, &id)).await.ok().flatten()
    }

    async fn season_episodes(&self, series_id: &str, season: u32) -> Vec<u32> {
        let catalog = self.catalog.clone();
        let series = series_id.to_owned();
        let ids = self.db.run(move |conn| catalog.season_episodes(conn, &series, i64::from(season))).await;
        ids.unwrap_or_default().iter().filter_map(|id| episode_number(id)).collect()
    }

    async fn name(&self, title_id: &str) -> Option<TitleName> {
        let id = title_id.to_owned();
        self.db
            .run(move |conn| {
                let row = conn
                    .prepare_cached("SELECT title, year FROM titles WHERE id = ?1")?
                    .query_row([id], |row| {
                        Ok(TitleName {
                            title: row.get(0)?,
                            year: row.get(1)?,
                        })
                    })
                    .optional()?;
                Ok(row)
            })
            .await
            .ok()
            .flatten()
    }
}
