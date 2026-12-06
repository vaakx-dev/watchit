use std::collections::HashSet;

use serde::Serialize;
use ts_rs::TS;

use super::result::Candidate;
use crate::quality::{Quality, QualityProfile};
use crate::release::Resolution;

const FAST_SEEDERS: u32 = 40;
const GOOD_SEEDERS: u32 = 10;
const SLOW_SEEDERS: u32 = 3;
const SMALL_EPISODE_BYTES: u64 = 1_200 * 1024 * 1024;
const SMALL_MOVIE_BYTES: u64 = 2_500 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "torrents/")]
pub enum SourceHealth {
    Fast,
    Good,
    Slow,
    #[default]
    Poor,
}

impl SourceHealth {
    pub fn from_seeders(seeders: Option<u32>) -> Self {
        match seeders.unwrap_or(0) {
            FAST_SEEDERS.. => Self::Fast,
            GOOD_SEEDERS.. => Self::Good,
            SLOW_SEEDERS.. => Self::Slow,
            _ => Self::Poor,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Good => "Good",
            Self::Slow => "Slow",
            Self::Poor => "Poor",
        }
    }
}

pub fn quality_label(resolution: Option<Resolution>) -> &'static str {
    match resolution {
        Some(Resolution::Uhd) => "4K",
        Some(Resolution::Qhd) => "1440p",
        Some(Resolution::FullHd) => "1080p",
        Some(Resolution::Hd) => "720p",
        Some(Resolution::Sd | Resolution::Low) => "SD",
        None => "Unknown",
    }
}

fn is_small_file(size_bytes: Option<u64>, is_episode: bool, season_pack: bool) -> bool {
    if season_pack {
        return false;
    }
    let Some(size) = size_bytes else { return false };
    let limit = if is_episode { SMALL_EPISODE_BYTES } else { SMALL_MOVIE_BYTES };
    size > 0 && size <= limit
}

pub struct DescribeContext<'a> {
    pub quality: &'a Quality,
    pub is_episode: bool,
    pub cached_hashes: &'a HashSet<String>,
    pub active_pack_hashes: &'a HashSet<String>,
}

fn summary_for(candidate: &Candidate, health: SourceHealth, quality_text: &str, profile: QualityProfile) -> String {
    let hdr = !candidate.result.hdr.is_empty();
    match (health, profile, candidate.result.resolution) {
        (SourceHealth::Fast, QualityProfile::Compact, _) => format!("Compact {quality_text}"),
        (SourceHealth::Fast | SourceHealth::Good, QualityProfile::Best, Some(Resolution::Uhd)) if hdr => "4K HDR".to_owned(),
        (SourceHealth::Fast | SourceHealth::Good, _, _) if hdr => format!("{} {quality_text} HDR", health.label()),
        _ if quality_text == "Unknown" => format!("{} stream", health.label()),
        _ => format!("{} {quality_text}", health.label()),
    }
}

fn recommendation_reason(
    candidate: &Candidate,
    health: SourceHealth,
    quality_text: &str,
    context: &DescribeContext<'_>,
) -> Option<String> {
    if candidate.result.seeders == Some(0) || candidate.traits.cam {
        return None;
    }
    if context.cached_hashes.contains(&candidate.result.info_hash) {
        return Some("Already downloaded".to_owned());
    }
    if context.active_pack_hashes.contains(&candidate.result.info_hash) {
        return Some("Same season pack".to_owned());
    }
    if health == SourceHealth::Poor {
        return None;
    }
    let detail = match context.quality.profile {
        QualityProfile::Compact => format!("Compact {quality_text}"),
        QualityProfile::Balanced => format!("{} {quality_text}", health.label()),
        QualityProfile::Best => {
            if candidate.result.resolution == Some(Resolution::Uhd) && !candidate.result.hdr.is_empty() {
                "Best 4K HDR".to_owned()
            } else {
                format!("Best {quality_text}")
            }
        }
    };
    Some(format!("Recommended · {detail}"))
}

fn tags_for(candidate: &Candidate, context: &DescribeContext<'_>) -> Vec<String> {
    let mut tags = Vec::new();
    if context.cached_hashes.contains(&candidate.result.info_hash) {
        tags.push("Downloaded".to_owned());
    }
    if context.active_pack_hashes.contains(&candidate.result.info_hash) {
        tags.push("Same season pack".to_owned());
    } else if candidate.result.season_pack {
        tags.push("Season pack".to_owned());
    }
    if !candidate.result.hdr.is_empty() {
        tags.push("HDR".to_owned());
    }
    if is_small_file(candidate.result.size_bytes, context.is_episode, candidate.result.season_pack) {
        tags.push("Small file".to_owned());
    }
    tags
}

pub fn enrich(candidates: &mut [Candidate], context: &DescribeContext<'_>) {
    for (position, candidate) in candidates.iter_mut().enumerate() {
        let health = SourceHealth::from_seeders(candidate.result.seeders);
        let quality_text = quality_label(candidate.result.resolution);
        candidate.result.quality_label = quality_text.to_owned();
        candidate.result.health = health;
        candidate.result.summary = summary_for(candidate, health, quality_text, context.quality.profile);
        candidate.result.tags = tags_for(candidate, context);
        candidate.result.recommended_reason = if position == 0 {
            recommendation_reason(candidate, health, quality_text, context)
        } else {
            None
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::Hdr;
    use crate::search::result::{TorrentResult, Traits};

    fn make_candidate(hash: &str, resolution: Option<Resolution>, seeders: Option<u32>, size_mb: u64, pack: bool, hdr: Vec<Hdr>) -> Candidate {
        Candidate {
            result: TorrentResult {
                info_hash: hash.to_owned(),
                file_index: Some(0),
                name: "Show.S01E01.1080p.WEB-DL.x265-GRP".to_owned(),
                filename: None,
                resolution,
                hdr,
                video_codec: Some("HEVC".to_owned()),
                audio: Some("DD+ 5.1".to_owned()),
                size_bytes: Some(size_mb * 1024 * 1024),
                seeders,
                site: Some("Torrentio".to_owned()),
                languages: Vec::new(),
                season_pack: pack,
                quality_label: String::new(),
                health: SourceHealth::Poor,
                summary: String::new(),
                recommended_reason: None,
                tags: Vec::new(),
            },
            traits: Traits {
                dolby_vision_without_fallback: false,
                remux: false,
                disc_image: false,
                cam: false,
                three_d: false,
            },
            trackers: Vec::new(),
        }
    }

    #[test]
    fn enriches_plain_english_labels_health_tags_and_top_reason() {
        let quality = Quality::default();
        let cached = HashSet::new();
        let active_packs = HashSet::from(["pack_hash".to_owned()]);
        let context = DescribeContext {
            quality: &quality,
            is_episode: true,
            cached_hashes: &cached,
            active_pack_hashes: &active_packs,
        };
        let mut items = vec![
            make_candidate("pack_hash", Some(Resolution::FullHd), Some(65), 1_000, true, Vec::new()),
            make_candidate("small_720", Some(Resolution::Hd), Some(18), 600, false, Vec::new()),
            make_candidate("uhd_hdr", Some(Resolution::Uhd), Some(2), 14_000, false, vec![Hdr::Hdr10]),
        ];

        enrich(&mut items, &context);

        assert_eq!(items[0].result.quality_label, "1080p");
        assert_eq!(items[0].result.health, SourceHealth::Fast);
        assert_eq!(items[0].result.summary, "Fast 1080p");
        assert_eq!(items[0].result.recommended_reason.as_deref(), Some("Same season pack"));
        assert_eq!(items[0].result.tags, vec!["Same season pack"]);

        assert_eq!(items[1].result.quality_label, "720p");
        assert_eq!(items[1].result.health, SourceHealth::Good);
        assert_eq!(items[1].result.recommended_reason, None);
        assert_eq!(items[1].result.tags, vec!["Small file"]);

        assert_eq!(items[2].result.quality_label, "4K");
        assert_eq!(items[2].result.health, SourceHealth::Poor);
        assert_eq!(items[2].result.tags, vec!["HDR"]);
    }
}
