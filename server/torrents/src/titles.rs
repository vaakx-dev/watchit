use async_trait::async_trait;

#[derive(Clone, Debug)]
pub struct TitleName {
    pub title: String,
    pub year: Option<i64>,
}

#[async_trait]
pub trait Titles: Send + Sync {
    async fn runtime_minutes(&self, title_id: &str) -> Option<u32>;

    async fn season_episodes(&self, series_id: &str, season: u32) -> Vec<u32>;

    async fn name(&self, title_id: &str) -> Option<TitleName>;
}
