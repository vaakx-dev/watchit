use std::path::{Path, PathBuf};

use serde::Serialize;

const SUBTITLE_EXTS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "sup"];
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "m4v", "ts", "m2ts"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropKind {
    Subtitle,
    Torrent,
    Video,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileDropPayload {
    pub paths: Vec<String>,
    pub subtitles: Vec<String>,
    pub torrents: Vec<String>,
    pub videos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTargets {
    pub urls: Vec<String>,
    pub files: Vec<PathBuf>,
}

pub fn classify_path(path: &Path) -> DropKind {
    let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
        return DropKind::Other;
    };
    let lower = ext.to_ascii_lowercase();
    if lower == "torrent" {
        DropKind::Torrent
    } else if SUBTITLE_EXTS.contains(&lower.as_str()) {
        DropKind::Subtitle
    } else if VIDEO_EXTS.contains(&lower.as_str()) {
        DropKind::Video
    } else {
        DropKind::Other
    }
}

pub fn build_drop_payload(paths: &[PathBuf]) -> FileDropPayload {
    let mut all = Vec::with_capacity(paths.len());
    let mut subtitles = Vec::new();
    let mut torrents = Vec::new();
    let mut videos = Vec::new();
    for path in paths {
        let text = path.to_string_lossy().into_owned();
        match classify_path(path) {
            DropKind::Subtitle => subtitles.push(text.clone()),
            DropKind::Torrent => torrents.push(text.clone()),
            DropKind::Video => videos.push(text.clone()),
            DropKind::Other => {}
        }
        all.push(text);
    }
    FileDropPayload {
        paths: all,
        subtitles,
        torrents,
        videos,
    }
}

pub fn classify_cli_args(args: &[String]) -> LaunchTargets {
    let mut urls = Vec::new();
    let mut files = Vec::new();
    for arg in args.iter().skip(1) {
        if arg.starts_with('-') {
            continue;
        }
        if is_magnet(arg) {
            urls.push(arg.clone());
            continue;
        }
        let path = PathBuf::from(arg);
        if classify_path(&path) != DropKind::Other {
            files.push(path);
        }
    }
    LaunchTargets { urls, files }
}

fn is_magnet(value: &str) -> bool {
    value
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("magnet:"))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{DropKind, build_drop_payload, classify_cli_args, classify_path};

    #[test]
    fn classifies_subtitles_torrents_and_videos_case_insensitively() {
        assert_eq!(classify_path(Path::new("movie.SRT")), DropKind::Subtitle);
        assert_eq!(classify_path(Path::new("episode.ass")), DropKind::Subtitle);
        assert_eq!(classify_path(Path::new("captions.vtt")), DropKind::Subtitle);
        assert_eq!(classify_path(Path::new("release.TORRENT")), DropKind::Torrent);
        assert_eq!(classify_path(Path::new("film.mkv")), DropKind::Video);
        assert_eq!(classify_path(Path::new("notes.txt")), DropKind::Other);
    }

    #[test]
    fn builds_grouped_drop_payload() {
        let paths = vec![
            PathBuf::from("a.srt"),
            PathBuf::from("b.torrent"),
            PathBuf::from("c.mp4"),
            PathBuf::from("d.txt"),
        ];
        let payload = build_drop_payload(&paths);
        assert_eq!(payload.paths.len(), 4);
        assert_eq!(payload.subtitles, vec!["a.srt"]);
        assert_eq!(payload.torrents, vec!["b.torrent"]);
        assert_eq!(payload.videos, vec!["c.mp4"]);
    }

    #[test]
    fn classifies_single_instance_cli_args() {
        let args = vec![
            "watchit.exe".to_string(),
            "--hidden".to_string(),
            "MAGNET:?xt=urn:btih:1234".to_string(),
            "C:\\Downloads\\show.torrent".to_string(),
            "C:\\Subtitles\\en.vtt".to_string(),
            "ignored.txt".to_string(),
        ];
        let targets = classify_cli_args(&args);
        assert_eq!(targets.urls, vec!["MAGNET:?xt=urn:btih:1234"]);
        assert_eq!(
            targets.files,
            vec![
                PathBuf::from("C:\\Downloads\\show.torrent"),
                PathBuf::from("C:\\Subtitles\\en.vtt"),
            ]
        );
    }

    #[test]
    fn handles_multibyte_unicode_paths_without_panicking() {
        let args = vec![
            "watchit.exe".to_string(),
            "D:\\アニメ\\ep1.mkv".to_string(),
            "アニメ".to_string(),
        ];
        let targets = classify_cli_args(&args);
        assert!(targets.urls.is_empty());
        assert_eq!(targets.files, vec![PathBuf::from("D:\\アニメ\\ep1.mkv")]);
    }
}
