use std::collections::BTreeSet;

use crate::title_id::TitleId;
use crate::transfers::model::Kind;
use crate::transfers::{Entry, Progress};

const FILES_AHEAD: usize = 2;

struct File {
    episode: Option<(u32, u32)>,
    index: usize,
    done: bool,
}

fn episode_of(title_id: Option<&str>) -> Option<(u32, u32)> {
    match TitleId::parse(title_id?).ok()? {
        TitleId::Episode { season, episode, .. } => Some((season, episode)),
        TitleId::Title(_) => None,
    }
}

pub fn wanted_files(entry: &Entry, progress: &Progress) -> BTreeSet<usize> {
    let mut files: Vec<File> = entry
        .files
        .iter()
        .zip(&progress.per_file)
        .map(|(file, (_, have))| File {
            episode: episode_of(file.title_id.as_deref()),
            index: file.index,
            done: *have >= file.size_bytes,
        })
        .collect();
    if files.iter().filter(|file| file.episode.is_some()).count() < 2 {
        return entry.selected();
    }
    files.sort_by_key(|file| (file.episode.is_none(), file.episode, file.index));
    let done = files.iter().filter(|file| file.done).map(|file| file.index);
    let watched = entry.focus.filter(|index| entry.files.iter().any(|file| file.index == *index));
    let prebuffered = entry
        .prebuffer_file
        .filter(|index| entry.files.iter().any(|file| file.index == *index));
    if entry.record.kind == Kind::Stream && (watched.is_some() || prebuffered.is_some()) {
        let companions = files.iter().filter(|file| file.episode.is_none()).map(|file| file.index);
        return done.chain(companions).chain(watched).chain(prebuffered).collect();
    }
    let next = files.iter().filter(|file| !file.done).take(FILES_AHEAD).map(|file| file.index);
    done.chain(next).chain(watched).chain(prebuffered).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::transfers::{FileRecord, Record};

    fn pack_entry(kind: Kind, focus: Option<usize>) -> (Entry, Progress) {
        let record = Record {
            info_hash: "a".repeat(40),
            name: "Show.S01.1080p".to_owned(),
            title_id: "tt1234567".to_owned(),
            kind,
            paused: false,
            added_at: 1,
            last_used_at: 1,
            uploaded_bytes: 0,
            seeded_seconds: 0,
            isolated: true,
            trackers: crate::engine::Trackers::Public(Vec::new()),
            error: None,
            picks: Vec::new(),
            notify_when_ready: false,
            pinned: false,
            download_dir: PathBuf::from("D:\\Media\\Torrents"),
        };
        let files = vec![
            FileRecord { index: 0, name: "Show.S01E01.mkv".to_owned(), size_bytes: 1000, title_id: Some("tt1234567:1:1".to_owned()) },
            FileRecord { index: 1, name: "Show.S01E02.mkv".to_owned(), size_bytes: 1000, title_id: Some("tt1234567:1:2".to_owned()) },
            FileRecord { index: 2, name: "Show.S01E03.mkv".to_owned(), size_bytes: 1000, title_id: Some("tt1234567:1:3".to_owned()) },
            FileRecord { index: 3, name: "Show.S01E02.en.srt".to_owned(), size_bytes: 50, title_id: None },
        ];
        let mut entry = Entry::new(record, files);
        entry.focus = focus;
        let progress = Progress {
            size_bytes: 3050,
            downloaded_bytes: 200,
            per_file: vec![(0, 200), (1, 0), (2, 0), (3, 0)],
            stats: None,
        };
        (entry, progress)
    }

    #[test]
    fn stream_pack_focuses_only_active_episode_and_companions() {
        let (entry, progress) = pack_entry(Kind::Stream, Some(1));
        assert_eq!(wanted_files(&entry, &progress), BTreeSet::from([1, 3]));
    }

    #[test]
    fn download_pack_keeps_lookahead_plus_focus() {
        let (entry, progress) = pack_entry(Kind::Download, Some(2));
        assert_eq!(wanted_files(&entry, &progress), BTreeSet::from([0, 1, 2]));
    }
}
