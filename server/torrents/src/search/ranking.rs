use std::cmp::Ordering;
use std::collections::HashSet;

use super::result::Candidate;
use crate::quality::{Quality, QualityProfile, Stance};
use crate::release::Resolution;

const MEGABITS_PER_SWARM_DOUBLING: f64 = 10.0;
const COMFORTABLE_HEADROOM: f64 = 1.5;
const MIN_HEALTHY_SEEDERS: u32 = 3;
const MIN_SANE_BITRATE_MBPS: f64 = 0.25;
const SEASON_PACK_BITRATE_CAP_MBPS: f64 = 35.0;
const BITRATE_PENALTY_WEIGHT: f64 = 3.0;
const TINY_FILE_PENALTY: f64 = 6.0;
const LEGACY_CODEC_PENALTY: f64 = 1.5;
const DOLBY_VISION_WITHOUT_FALLBACK_PENALTY: f64 = 3.5;
const UNREQUESTED_HDR_PENALTY: f64 = 0.5;
const BALANCED_REMUX_PENALTY: f64 = 3.0;
const COMPACT_REMUX_PENALTY: f64 = 4.0;
const BEST_REMUX_PENALTY: f64 = 1.0;
const DISC_IMAGE_PENALTY: f64 = 6.0;
const THREE_D_PENALTY: f64 = 4.0;
const SWEET_SPOT_BONUS: f64 = 1.5;
const OVERSIZED_PENALTY_WEIGHT: f64 = 2.0;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

pub struct RankContext<'a> {
    pub quality: &'a Quality,
    pub runtime_minutes: Option<u32>,
    pub is_episode: bool,
    pub failed: &'a HashSet<String>,
    pub cached_hashes: &'a HashSet<String>,
    pub active_pack_hashes: &'a HashSet<String>,
}

fn swarm_doublings(candidate: &Candidate) -> f64 {
    (f64::from(candidate.result.seeders.unwrap_or(1)) + 1.0).log2()
}

fn raw_bitrate_megabits(candidate: &Candidate, runtime_minutes: Option<u32>) -> Option<f64> {
    let seconds = f64::from(runtime_minutes.filter(|minutes| *minutes > 0)?) * 60.0;
    let bytes = candidate.result.size_bytes? as f64;
    Some(bytes * 8.0 / seconds / 1_000_000.0)
}

fn effective_bitrate_megabits(candidate: &Candidate, runtime_minutes: Option<u32>) -> Option<f64> {
    let bitrate = raw_bitrate_megabits(candidate, runtime_minutes)?;
    if candidate.result.season_pack && !candidate.traits.remux && bitrate > SEASON_PACK_BITRATE_CAP_MBPS {
        return None;
    }
    Some(bitrate)
}

fn is_tiny(candidate: &Candidate, runtime_minutes: Option<u32>) -> bool {
    raw_bitrate_megabits(candidate, runtime_minutes).is_some_and(|bitrate| bitrate < MIN_SANE_BITRATE_MBPS)
}

fn swarm_capacity_megabits(candidate: &Candidate) -> f64 {
    MEGABITS_PER_SWARM_DOUBLING * swarm_doublings(candidate)
}

fn streamable(candidate: &Candidate, runtime_minutes: Option<u32>) -> bool {
    if is_tiny(candidate, runtime_minutes) {
        return false;
    }
    let enough_seeders = candidate.result.seeders.is_some_and(|seeders| seeders >= MIN_HEALTHY_SEEDERS);
    let keeps_up = effective_bitrate_megabits(candidate, runtime_minutes)
        .is_none_or(|bitrate| swarm_capacity_megabits(candidate) >= bitrate * COMFORTABLE_HEADROOM);
    enough_seeders && keeps_up
}

fn bitrate_penalty(candidate: &Candidate, runtime_minutes: Option<u32>) -> f64 {
    if is_tiny(candidate, runtime_minutes) {
        return TINY_FILE_PENALTY;
    }
    let Some(bitrate) = effective_bitrate_megabits(candidate, runtime_minutes) else {
        return 0.0;
    };
    let headroom = swarm_capacity_megabits(candidate) / bitrate.max(0.1);
    if headroom >= COMFORTABLE_HEADROOM {
        0.0
    } else {
        BITRATE_PENALTY_WEIGHT * (COMFORTABLE_HEADROOM / headroom.max(0.01)).log2()
    }
}

fn size_adjustment(candidate: &Candidate, context: &RankContext<'_>) -> f64 {
    if candidate.result.season_pack {
        return 0.0;
    }
    let Some(size_bytes) = candidate.result.size_bytes else {
        return 0.0;
    };
    let gib = size_bytes as f64 / GIB;
    let (min_sweet, max_sweet, soft_max) = match (context.quality.profile, context.is_episode) {
        (QualityProfile::Compact, true) => (0.2, 1.5, 2.0),
        (QualityProfile::Compact, false) => (0.7, 3.0, 4.0),
        (QualityProfile::Balanced, true) => (0.5, 3.5, 4.5),
        (QualityProfile::Balanced, false) => (1.5, 8.0, 12.0),
        (QualityProfile::Best, _) => return 0.0,
    };
    if (min_sweet..=max_sweet).contains(&gib) {
        return SWEET_SPOT_BONUS;
    }
    if gib > soft_max {
        return -OVERSIZED_PENALTY_WEIGHT * (gib / soft_max).log2();
    }
    0.0
}

fn legacy_codec(candidate: &Candidate) -> bool {
    matches!(candidate.result.video_codec.as_deref(), Some("XviD" | "MPEG-2"))
}

fn format_penalty(candidate: &Candidate, quality: &Quality) -> f64 {
    let traits = &candidate.traits;
    let remux_penalty = match quality.profile {
        QualityProfile::Compact => COMPACT_REMUX_PENALTY,
        QualityProfile::Balanced => BALANCED_REMUX_PENALTY,
        QualityProfile::Best => BEST_REMUX_PENALTY,
    };
    let unrequested_hdr = quality.profile != QualityProfile::Best
        && quality.hdr != Stance::Prefer
        && !candidate.result.hdr.is_empty();
    let uhd_in_compact_or_balanced =
        quality.profile != QualityProfile::Best && candidate.result.resolution == Some(Resolution::Uhd);
    [
        (traits.dolby_vision_without_fallback, DOLBY_VISION_WITHOUT_FALLBACK_PENALTY),
        (traits.remux, remux_penalty),
        (traits.disc_image, DISC_IMAGE_PENALTY),
        (traits.three_d, THREE_D_PENALTY),
        (legacy_codec(candidate), LEGACY_CODEC_PENALTY),
        (unrequested_hdr, UNREQUESTED_HDR_PENALTY),
        (uhd_in_compact_or_balanced, 1.5),
    ]
    .into_iter()
    .filter(|(applies, _)| *applies)
    .map(|(_, penalty)| penalty)
    .sum()
}

fn score(candidate: &Candidate, context: &RankContext<'_>) -> f64 {
    swarm_doublings(candidate)
        + size_adjustment(candidate, context)
        - bitrate_penalty(candidate, context.runtime_minutes)
        - format_penalty(candidate, context.quality)
}

fn local_priority(candidate: &Candidate, context: &RankContext<'_>) -> u8 {
    if context.cached_hashes.contains(&candidate.result.info_hash) {
        0
    } else if context.active_pack_hashes.contains(&candidate.result.info_hash) {
        1
    } else {
        2
    }
}

fn order(a: &Candidate, b: &Candidate, context: &RankContext<'_>) -> Ordering {
    let dead = |candidate: &Candidate| candidate.result.seeders == Some(0);
    let recently_failed = |candidate: &Candidate| context.failed.contains(&candidate.result.info_hash);
    dead(a)
        .cmp(&dead(b))
        .then_with(|| recently_failed(a).cmp(&recently_failed(b)))
        .then_with(|| a.traits.cam.cmp(&b.traits.cam))
        .then_with(|| context.quality.avoids(a).cmp(&context.quality.avoids(b)))
        .then_with(|| local_priority(a, context).cmp(&local_priority(b, context)))
        .then_with(|| streamable(b, context.runtime_minutes).cmp(&streamable(a, context.runtime_minutes)))
        .then_with(|| {
            context
                .quality
                .resolution_rank(a.result.resolution)
                .cmp(&context.quality.resolution_rank(b.result.resolution))
        })
        .then_with(|| context.quality.likes(b).cmp(&context.quality.likes(a)))
        .then_with(|| {
            score(b, context)
                .partial_cmp(&score(a, context))
                .unwrap_or(Ordering::Equal)
        })
        .then_with(|| b.result.seeders.cmp(&a.result.seeders))
}

pub fn rank(candidates: &mut [Candidate], context: &RankContext<'_>) {
    candidates.sort_by(|a, b| order(a, b, context));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::Stance;
    use crate::release::{Hdr, Resolution};
    use crate::search::describe::SourceHealth;
    use crate::search::result::{TorrentResult, Traits};

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0
        }

        fn bit(&mut self) -> bool {
            (self.next() & 1) == 1
        }

        fn usize(&mut self, max: usize) -> usize {
            (self.next() as usize) % max
        }
    }

    fn candidate(hash: &str, seeders: Option<u32>, resolution: Option<Resolution>, cam: bool) -> Candidate {
        Candidate {
            result: TorrentResult {
                info_hash: hash.to_owned(),
                file_index: Some(0),
                name: hash.to_owned(),
                filename: None,
                resolution,
                hdr: Vec::new(),
                video_codec: None,
                audio: None,
                size_bytes: Some(2 * 1024 * 1024 * 1024),
                seeders,
                site: None,
                languages: Vec::new(),
                season_pack: false,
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
                cam,
                three_d: false,
            },
            trackers: Vec::new(),
        }
    }

    fn random_candidate(rng: &mut Rng, id: usize) -> Candidate {
        let resolutions = [
            None,
            Some(Resolution::Uhd),
            Some(Resolution::Qhd),
            Some(Resolution::FullHd),
            Some(Resolution::Hd),
            Some(Resolution::Sd),
            Some(Resolution::Low),
        ];
        let seeders = match rng.usize(5) {
            0 => None,
            1 => Some(0),
            2 => Some(1),
            3 => Some(5),
            _ => Some((rng.next() % 500) as u32),
        };
        let mut hdr = Vec::new();
        if rng.bit() {
            hdr.push(Hdr::Hdr10);
        }
        if rng.bit() {
            hdr.push(Hdr::DolbyVision);
        }
        let languages = match rng.usize(3) {
            0 => Vec::new(),
            1 => vec!["en".to_owned()],
            _ => vec!["fr".to_owned()],
        };
        Candidate {
            result: TorrentResult {
                info_hash: format!("{id:040x}"),
                file_index: Some(0),
                name: format!("Release.{id}"),
                filename: None,
                resolution: resolutions[rng.usize(resolutions.len())],
                hdr,
                video_codec: None,
                audio: None,
                size_bytes: rng.bit().then(|| (rng.next() % 40_000 + 100) * 1024 * 1024),
                seeders,
                site: None,
                languages,
                season_pack: rng.bit(),
                quality_label: String::new(),
                health: SourceHealth::Poor,
                summary: String::new(),
                recommended_reason: None,
                tags: Vec::new(),
            },
            traits: Traits {
                dolby_vision_without_fallback: rng.bit(),
                remux: rng.bit(),
                disc_image: rng.bit(),
                cam: rng.bit(),
                three_d: rng.bit(),
            },
            trackers: Vec::new(),
        }
    }

    #[test]
    fn breaking_bad_balanced_picks_1080p_over_giant_4k_and_profiles_switch_cleanly() {
        let mut giant_4k = candidate("bb_4k", Some(220), Some(Resolution::Uhd), false);
        giant_4k.result.size_bytes = Some(14 * 1024 * 1024 * 1024);
        giant_4k.result.hdr = vec![Hdr::Hdr10];
        giant_4k.traits.remux = true;

        let mut balanced_1080p = candidate("bb_1080p", Some(90), Some(Resolution::FullHd), false);
        balanced_1080p.result.size_bytes = Some(1_800 * 1024 * 1024);
        balanced_1080p.result.video_codec = Some("HEVC".to_owned());

        let mut compact_720p = candidate("bb_720p", Some(70), Some(Resolution::Hd), false);
        compact_720p.result.size_bytes = Some(650 * 1024 * 1024);
        compact_720p.result.video_codec = Some("AVC".to_owned());

        let empty = HashSet::new();

        let balanced = Quality::default();
        let mut items = vec![giant_4k.clone(), compact_720p.clone(), balanced_1080p.clone()];
        rank(
            &mut items,
            &RankContext {
                quality: &balanced,
                runtime_minutes: Some(47),
                is_episode: true,
                failed: &empty,
                cached_hashes: &empty,
                active_pack_hashes: &empty,
            },
        );
        assert_eq!(items[0].result.info_hash, "bb_1080p");

        let compact = balanced.with_profile(QualityProfile::Compact);
        let mut items = vec![giant_4k.clone(), balanced_1080p.clone(), compact_720p.clone()];
        rank(
            &mut items,
            &RankContext {
                quality: &compact,
                runtime_minutes: Some(47),
                is_episode: true,
                failed: &empty,
                cached_hashes: &empty,
                active_pack_hashes: &empty,
            },
        );
        assert_eq!(items[0].result.info_hash, "bb_720p");

        let best = balanced.with_profile(QualityProfile::Best);
        let mut items = vec![compact_720p, balanced_1080p, giant_4k];
        rank(
            &mut items,
            &RankContext {
                quality: &best,
                runtime_minutes: Some(47),
                is_episode: true,
                failed: &empty,
                cached_hashes: &empty,
                active_pack_hashes: &empty,
            },
        );
        assert_eq!(items[0].result.info_hash, "bb_4k");
    }

    #[test]
    fn prefers_live_non_cam_matching_resolution() {
        let quality = Quality::default();
        let mut items = vec![
            candidate("dead", Some(0), Some(Resolution::FullHd), false),
            candidate("cam", Some(200), Some(Resolution::FullHd), true),
            candidate("uhd", Some(100), Some(Resolution::Uhd), false),
            candidate("fhd", Some(50), Some(Resolution::FullHd), false),
        ];
        let empty = HashSet::new();
        rank(
            &mut items,
            &RankContext {
                quality: &quality,
                runtime_minutes: Some(120),
                is_episode: false,
                failed: &empty,
                cached_hashes: &empty,
                active_pack_hashes: &empty,
            },
        );
        let hashes: Vec<&str> = items.iter().map(|item| item.result.info_hash.as_str()).collect();
        assert_eq!(hashes, vec!["fhd", "uhd", "cam", "dead"]);
    }

    #[test]
    fn demotes_failed_tiny_and_legacy_and_handles_season_pack_size() {
        let quality = Quality::default();
        let mut pack = candidate("pack", Some(120), Some(Resolution::FullHd), false);
        pack.result.season_pack = true;
        pack.result.size_bytes = Some(45 * 1024 * 1024 * 1024);

        let mut tiny = candidate("tiny", Some(300), Some(Resolution::FullHd), false);
        tiny.result.size_bytes = Some(15 * 1024 * 1024);

        let mut legacy = candidate("legacy", Some(80), Some(Resolution::FullHd), false);
        legacy.result.video_codec = Some("XviD".to_owned());

        let healthy = candidate("healthy", Some(80), Some(Resolution::FullHd), false);
        let recently_failed = candidate("failed", Some(500), Some(Resolution::FullHd), false);

        let failed = HashSet::from(["failed".to_owned()]);
        let empty = HashSet::new();
        let mut items = vec![recently_failed, tiny, legacy, healthy, pack];
        rank(
            &mut items,
            &RankContext {
                quality: &quality,
                runtime_minutes: Some(45),
                is_episode: true,
                failed: &failed,
                cached_hashes: &empty,
                active_pack_hashes: &empty,
            },
        );
        let hashes: Vec<&str> = items.iter().map(|item| item.result.info_hash.as_str()).collect();
        assert_eq!(hashes, vec!["healthy", "pack", "legacy", "tiny", "failed"]);
    }

    #[test]
    fn seeded_order_is_consistent_and_idempotent() {
        let mut rng = Rng(0xABCD_1234_5678);
        let profiles = [QualityProfile::Compact, QualityProfile::Balanced, QualityProfile::Best];
        let stances = [Stance::Prefer, Stance::Allow, Stance::Avoid];
        let runtimes = [None, Some(0), Some(45), Some(140)];
        for _ in 0..40 {
            let quality = Quality {
                profile: profiles[rng.usize(profiles.len())],
                resolution: Resolution::FullHd,
                hdr: stances[rng.usize(stances.len())],
                dolby_vision: stances[rng.usize(stances.len())],
                max_size_bytes: None,
                languages: if rng.bit() { vec!["en".to_owned()] } else { Vec::new() },
                hide_cam: false,
            };
            let runtime = runtimes[rng.usize(runtimes.len())];
            let mut items: Vec<Candidate> = (0..18).map(|id| random_candidate(&mut rng, id)).collect();
            let failed: HashSet<String> = items
                .iter()
                .filter(|_| rng.usize(5) == 0)
                .map(|item| item.result.info_hash.clone())
                .collect();
            let cached: HashSet<String> = items
                .iter()
                .filter(|_| rng.usize(7) == 0)
                .map(|item| item.result.info_hash.clone())
                .collect();
            let packs: HashSet<String> = items
                .iter()
                .filter(|_| rng.usize(6) == 0)
                .map(|item| item.result.info_hash.clone())
                .collect();
            let context = RankContext {
                quality: &quality,
                runtime_minutes: runtime,
                is_episode: rng.bit(),
                failed: &failed,
                cached_hashes: &cached,
                active_pack_hashes: &packs,
            };
            for a in &items {
                assert_eq!(order(a, a, &context), Ordering::Equal);
                for b in &items {
                    assert_eq!(order(a, b, &context), order(b, a, &context).reverse());
                }
            }
            rank(&mut items, &context);
            for pair in items.windows(2) {
                assert_ne!(order(&pair[0], &pair[1], &context), Ordering::Greater);
            }
            let first_pass: Vec<String> = items.iter().map(|item| item.result.info_hash.clone()).collect();
            rank(&mut items, &context);
            let second_pass: Vec<String> = items.iter().map(|item| item.result.info_hash.clone()).collect();
            assert_eq!(first_pass, second_pass);
        }
    }
}
