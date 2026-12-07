use std::collections::BTreeMap;

use super::record::{Choice, FileRecord, Pick};
use crate::engine::MetadataFile;
use crate::locations::subtitles::{self, Video};
use crate::release::{episode, files};
use crate::title_id::TitleId;

struct Context<'a> {
    title: TitleId,
    series: Option<String>,
    torrent_name: &'a str,
}

impl Context<'_> {
    fn episode_of(&self, file: &MetadataFile) -> Option<String> {
        let series = self.series.as_deref()?;
        let found = episode::file_episode(&file.path, self.torrent_name)?;
        Some(TitleId::episode(series, found.season, found.episode).to_string())
    }

    fn title_of(&self, file: &MetadataFile, explicit: bool) -> Option<String> {
        if !files::is_video(&file.path) {
            return None;
        }
        match &self.series {
            Some(_) => self
                .episode_of(file)
                .or_else(|| (explicit && self.title.is_episode()).then(|| self.title.to_string())),
            None => Some(self.title.to_string()),
        }
    }
}

fn main_file(available: &[MetadataFile]) -> Option<&MetadataFile> {
    available
        .iter()
        .filter(|file| files::is_feature(&file.path))
        .max_by_key(|file| file.size_bytes)
        .or_else(|| available.iter().max_by_key(|file| file.size_bytes))
}

fn record(file: &MetadataFile, title_id: Option<String>) -> FileRecord {
    FileRecord {
        index: file.index,
        name: file.path.clone(),
        size_bytes: file.size_bytes,
        title_id,
    }
}

fn with_subtitles(mut chosen: Vec<FileRecord>, available: &[MetadataFile], torrent_name: &str) -> Vec<FileRecord> {
    let videos: Vec<Video> = chosen
        .iter()
        .filter(|file| files::is_video(&file.name))
        .filter_map(|file| file.title_id.as_deref().map(|title_id| Video { path: &file.name, title_id }))
        .collect();
    let companions: Vec<FileRecord> = available
        .iter()
        .filter(|file| subtitles::is_subtitle(&file.path) && !chosen.iter().any(|known| known.index == file.index))
        .filter(|file| subtitles::owner(&file.path, &videos, torrent_name).is_some())
        .map(|file| record(file, None))
        .collect();
    chosen.extend(companions);
    chosen
}

fn pick_unlinked(choice: &Choice, available: &[MetadataFile]) -> Vec<FileRecord> {
    match choice {
        Choice::Files { indexes } => available
            .iter()
            .filter(|file| indexes.contains(&file.index))
            .map(|file| record(file, None))
            .collect(),
        Choice::Main => main_file(available).map(|file| record(file, None)).into_iter().collect(),
        Choice::All => available.iter().map(|file| record(file, None)).collect(),
        Choice::Season { .. } => Vec::new(),
    }
}

fn pick_files(pick: &Pick, available: &[MetadataFile], torrent_name: &str) -> Vec<FileRecord> {
    let Ok(title) = TitleId::parse(&pick.title_id) else {
        return pick_unlinked(&pick.choice, available);
    };
    let series = match &pick.choice {
        Choice::Season { .. } => Some(pick.title_id.clone()),
        _ => title.series().map(str::to_owned),
    };
    let context = Context { title, series, torrent_name };
    let chosen = match &pick.choice {
        Choice::Files { indexes } => available
            .iter()
            .filter(|file| indexes.contains(&file.index))
            .map(|file| record(file, context.title_of(file, true)))
            .collect(),
        Choice::Main => main_file(available)
            .map(|file| record(file, context.title_of(file, true)))
            .into_iter()
            .collect(),
        Choice::All => {
            let main = main_file(available).map(|file| file.index);
            available
                .iter()
                .map(|file| {
                    let title = match context.series {
                        Some(_) => context.title_of(file, false),
                        None => (Some(file.index) == main).then(|| context.title_of(file, true)).flatten(),
                    };
                    record(file, title)
                })
                .collect()
        }
        Choice::Season { season } => available
            .iter()
            .filter(|file| files::is_feature(&file.path))
            .filter(|file| episode::file_episode(&file.path, torrent_name).is_some_and(|found| found.season == *season))
            .map(|file| record(file, context.episode_of(file)))
            .collect(),
    };
    with_subtitles(chosen, available, torrent_name)
}

pub fn resolve(picks: &[Pick], available: &[MetadataFile], torrent_name: &str, existing: &[FileRecord]) -> Vec<FileRecord> {
    let mut chosen: BTreeMap<usize, FileRecord> = existing.iter().map(|file| (file.index, file.clone())).collect();
    for pick in picks {
        for file in pick_files(pick, available, torrent_name) {
            match chosen.get_mut(&file.index) {
                Some(known) if known.title_id.is_none() => known.title_id = file.title_id,
                Some(_) => {}
                None => {
                    chosen.insert(file.index, file);
                }
            }
        }
    }
    chosen.into_values().collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0
        }

        fn usize(&mut self, max: usize) -> usize {
            (self.next() as usize) % max
        }
    }

    fn file(index: usize, path: &str, size_bytes: u64) -> MetadataFile {
        MetadataFile {
            index,
            path: path.to_owned(),
            size_bytes,
        }
    }

    #[test]
    fn resolves_season_pack_with_subtitles_and_ignores_samples() {
        let available = vec![
            file(0, "Show.S01E01.1080p.mkv", 1_500_000_000),
            file(1, "Show.S01E01.1080p.en.srt", 40_000),
            file(2, "Show.S01E02.1080p.mkv", 1_600_000_000),
            file(3, "Show.S02E01.1080p.mkv", 1_700_000_000),
            file(4, "Sample/Show.S01E01.sample.mkv", 50_000_000),
        ];
        let picks = vec![Pick {
            title_id: "tt1234567".to_owned(),
            choice: Choice::Season { season: 1 },
        }];
        let chosen = resolve(&picks, &available, "Show.S01-S02.1080p", &[]);
        let indexes: Vec<usize> = chosen.iter().map(|item| item.index).collect();
        assert_eq!(indexes, vec![0, 1, 2]);
        assert_eq!(chosen[0].title_id.as_deref(), Some("tt1234567:1:1"));
        assert_eq!(chosen[1].title_id, None);
        assert_eq!(chosen[2].title_id.as_deref(), Some("tt1234567:1:2"));
    }

    #[test]
    fn merges_picks_without_overwriting_existing_title_ids() {
        let available = vec![
            file(0, "Show.S01E01.mkv", 1_000_000),
            file(1, "Show.S01E02.mkv", 1_000_000),
        ];
        let first = resolve(
            &[Pick {
                title_id: "tt1234567:1:1".to_owned(),
                choice: Choice::Files { indexes: vec![0] },
            }],
            &available,
            "Show.S01",
            &[],
        );
        let second = resolve(
            &[Pick {
                title_id: "tt1234567:1:2".to_owned(),
                choice: Choice::Files { indexes: vec![1] },
            }],
            &available,
            "Show.S01",
            &first,
        );
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].title_id.as_deref(), Some("tt1234567:1:1"));
        assert_eq!(second[1].title_id.as_deref(), Some("tt1234567:1:2"));
    }

    #[test]
    fn seeded_resolve_is_sorted_unique_and_idempotent() {
        let mut rng = Rng(0x91C4_5EED_0001);
        for _ in 0..80 {
            let count = rng.usize(10) + 1;
            let available: Vec<MetadataFile> = (0..count)
                .map(|idx| {
                    let season = (rng.usize(3) + 1) as u32;
                    let ep = (idx + 1) as u32;
                    let path = match rng.usize(4) {
                        0 => format!("Show.S{season:02}E{ep:02}.mkv"),
                        1 => format!("Show.S{season:02}E{ep:02}.en.srt"),
                        2 => format!("Sample/Show.S{season:02}E{ep:02}.sample.mkv"),
                        _ => format!("Extras/Featurette.{idx}.mp4"),
                    };
                    file(idx, &path, (rng.next() % 2_000_000) + 1000)
                })
                .collect();
            let picks = vec![
                Pick {
                    title_id: "tt7654321".to_owned(),
                    choice: match rng.usize(4) {
                        0 => Choice::Main,
                        1 => Choice::All,
                        2 => Choice::Season {
                            season: (rng.usize(3) + 1) as u32,
                        },
                        _ => Choice::Files {
                            indexes: vec![rng.usize(count)],
                        },
                    },
                },
            ];
            let once = resolve(&picks, &available, "Show.S01-S03", &[]);
            let twice = resolve(&picks, &available, "Show.S01-S03", &once);

            let valid: HashSet<usize> = available.iter().map(|item| item.index).collect();
            let mut seen = HashSet::new();
            for pair in once.windows(2) {
                assert!(pair[0].index < pair[1].index);
            }
            for item in &once {
                assert!(valid.contains(&item.index));
                assert!(seen.insert(item.index));
            }
            assert_eq!(once.len(), twice.len());
            for (a, b) in once.iter().zip(&twice) {
                assert_eq!((a.index, &a.name, a.size_bytes, &a.title_id), (b.index, &b.name, b.size_bytes, &b.title_id));
            }
        }
    }
}
