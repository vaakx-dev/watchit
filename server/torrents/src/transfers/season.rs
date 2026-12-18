use std::sync::Arc;

use futures::stream::{self, StreamExt};
use watchit_core::{AppError, AppResult};

use super::Transfers;
use super::model::{Kind, Transfer};
use super::record::{Choice, Pick};
use crate::quality::Quality;
use crate::search::Candidate;
use crate::title_id::TitleId;

const EPISODE_SEARCH_CONCURRENCY: usize = 6;

pub struct SeasonRequest {
    pub series: String,
    pub season: u32,
    pub info_hash: Option<String>,
    pub notify_when_ready: bool,
}

fn best_pack<'a>(found: &'a [Candidate], search: &crate::search::Search, replaces: Option<&str>) -> Option<&'a Candidate> {
    found
        .iter()
        .filter(|candidate| candidate.result.seeders.is_none_or(|seeders| seeders > 0))
        .filter(|candidate| Some(candidate.result.info_hash.as_str()) != replaces)
        .filter(|candidate| !search.is_failed(&candidate.result.info_hash))
        .find(|candidate| candidate.result.season_pack)
}

impl Transfers {
    pub async fn add_season(self: &Arc<Self>, request: SeasonRequest, quality: &Quality, replaces: Option<&str>) -> AppResult<Vec<Transfer>> {
        let TitleId::Title(series) = TitleId::parse(&request.series)? else {
            return Err(AppError::bad_request("A season download needs a series id."));
        };
        let SeasonRequest {
            season, notify_when_ready, ..
        } = request;
        let pack = |info_hash: String| {
            let pick = Pick {
                title_id: series.clone(),
                choice: Choice::Season { season },
            };
            async move {
                self.add(&info_hash, pick, Kind::Download, notify_when_ready)
                    .await
                    .map(|transfer| vec![transfer])
            }
        };
        if let Some(info_hash) = request.info_hash {
            if replaces.is_some_and(|original| original.eq_ignore_ascii_case(&info_hash)) {
                return Err(AppError::bad_request("Choose a different source."));
            }
            return pack(info_hash).await;
        }
        let episodes = self.titles.season_episodes(&series, season).await;
        let first = episodes.first().copied().unwrap_or(1);
        let found = self.search.ranked(&TitleId::episode(&series, season, first), quality).await?.candidates;
        if let Some(best) = best_pack(&found, &self.search, replaces) {
            return pack(best.result.info_hash.clone()).await;
        }
        if episodes.is_empty() {
            return Err(AppError::not_found(
                "No season pack was found and the season's episode list is unavailable.",
            ));
        }
        let searched: Vec<AppResult<(TitleId, Vec<Candidate>)>> = stream::iter(episodes)
            .map(|number| {
                let title = TitleId::episode(&series, season, number);
                let first_found = (number == first).then(|| found.clone());
                let search = self.search.clone();
                let quality = quality.clone();
                async move {
                    let candidates = match first_found {
                        Some(candidates) => candidates,
                        None => search.ranked(&title, &quality).await?.candidates,
                    };
                    Ok((title, candidates))
                }
            })
            .buffered(EPISODE_SEARCH_CONCURRENCY)
            .collect()
            .await;

        let mut planned = Vec::new();
        for outcome in searched {
            let (title, mut results) = outcome?;
            results.retain(|candidate| Some(candidate.result.info_hash.as_str()) != replaces);
            let Some(best) = results
                .iter()
                .find(|candidate| {
                    candidate.result.seeders.is_none_or(|seeders| seeders > 0)
                        && !candidate.traits.cam
                        && !self.search.is_failed(&candidate.result.info_hash)
                })
                .or_else(|| results.first())
            else {
                if replaces.is_some() {
                    return Err(AppError::not_found(
                        "No alternate source covers every episode. The original pack was kept.",
                    ));
                }
                continue;
            };
            let pick = Pick::files_or(&title.to_string(), best.result.file_index.map(|index| vec![index]), Choice::Main);
            planned.push((best.result.info_hash.clone(), pick));
        }
        let mut added = Vec::new();
        for (hash, pick) in planned {
            added.push(self.add(&hash, pick, Kind::Download, notify_when_ready).await?);
        }
        if added.is_empty() {
            return Err(AppError::not_found("No torrents were found for this season."));
        }
        Ok(added)
    }
}
