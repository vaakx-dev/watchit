use crate::source::{SourceFile, SourceInput, SourceRef};

pub const FIRST_INDEX: u32 = 10_000;

const VIDEO_EXTENSIONS: [&str; 10] = ["mkv", "mp4", "m4v", "avi", "mov", "wmv", "webm", "ts", "m2ts", "mpg"];

const LANGUAGES: [(&[&str], &str); 20] = [
    (&["en", "eng", "english"], "eng"),
    (&["es", "spa", "spanish", "espanol"], "spa"),
    (&["fr", "fre", "fra", "french"], "fre"),
    (&["de", "ger", "deu", "german"], "ger"),
    (&["it", "ita", "italian"], "ita"),
    (&["pt", "por", "portuguese", "brazilian"], "por"),
    (&["ru", "rus", "russian"], "rus"),
    (&["ja", "jpn", "japanese"], "jpn"),
    (&["ko", "kor", "korean"], "kor"),
    (&["zh", "chi", "zho", "chinese"], "chi"),
    (&["ar", "ara", "arabic"], "ara"),
    (&["nl", "dut", "nld", "dutch"], "dut"),
    (&["pl", "pol", "polish"], "pol"),
    (&["sv", "swe", "swedish"], "swe"),
    (&["tr", "tur", "turkish"], "tur"),
    (&["hi", "hin", "hindi"], "hin"),
    (&["da", "dan", "danish"], "dan"),
    (&["fi", "fin", "finnish"], "fin"),
    (&["cs", "cze", "ces", "czech"], "cze"),
    (&["el", "gre", "ell", "greek"], "gre"),
];

#[derive(Clone, Debug)]
pub struct ExternalSubtitle {
    pub index: u32,
    pub source: SourceRef,
    pub input: SourceInput,
    pub language: Option<String>,
    pub title: String,
    pub codec: &'static str,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub file_index: u32,
    pub language: Option<String>,
    pub title: String,
    pub codec: &'static str,
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

fn codec(path: &str) -> Option<&'static str> {
    match extension(path).as_str() {
        "srt" => Some("subrip"),
        "ass" => Some("ass"),
        "ssa" => Some("ssa"),
        "vtt" => Some("webvtt"),
        _ => None,
    }
}

fn split(path: &str) -> (String, String) {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    let (folder, name) = normalized.rsplit_once('/').unwrap_or(("", &normalized));
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    (folder.to_owned(), stem.to_owned())
}

fn language_of(stem: &str, video_stem: &str) -> Option<String> {
    let rest = stem.strip_prefix(video_stem).unwrap_or(stem);
    rest.split(|c: char| !c.is_alphanumeric()).find_map(|token| {
        LANGUAGES
            .iter()
            .find(|(names, _)| names.contains(&token))
            .map(|(_, code)| (*code).to_owned())
    })
}

pub fn matching(files: &[SourceFile], video: u32) -> Vec<Candidate> {
    let Some(video_file) = files.iter().find(|file| file.index == video) else {
        return Vec::new();
    };
    let (video_folder, video_stem) = split(&video_file.path);
    let sole_video = files
        .iter()
        .filter(|file| VIDEO_EXTENSIONS.contains(&extension(&file.path).as_str()))
        .count()
        <= 1;
    let mut found: Vec<Candidate> = files
        .iter()
        .filter_map(|file| {
            let codec = codec(&file.path)?;
            let (folder, stem) = split(&file.path);
            let near = folder == video_folder || folder.starts_with(&format!("{video_folder}/")) || video_folder.is_empty();
            let named = stem.starts_with(&video_stem) || folder.rsplit('/').next() == Some(video_stem.as_str());
            let belongs = if sole_video { true } else { near && named };
            belongs.then(|| Candidate {
                file_index: file.index,
                language: language_of(&stem, &video_stem),
                title: file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path).to_owned(),
                codec,
            })
        })
        .collect();
    found.sort_by(|a, b| a.title.cmp(&b.title));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(index: u32, path: &str) -> SourceFile {
        SourceFile {
            index,
            path: path.to_owned(),
        }
    }

    #[test]
    fn matches_external_subtitles_across_slash_and_backslash_paths() {
        let files = vec![
            file(0, r"Season 1\Show.S01E01.mkv"),
            file(1, r"Season 1\Show.S01E02.mkv"),
            file(2, r"Season 1\Subs\Show.S01E01.eng.srt"),
            file(3, r"Season 1\Subs\Show.S01E01\spanish.vtt"),
            file(4, r"Season 1\Subs\Show.S01E02.eng.srt"),
        ];
        let matched = matching(&files, 0);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].file_index, 2);
        assert_eq!(matched[0].language.as_deref(), Some("eng"));
        assert_eq!(matched[0].codec, "subrip");
        assert_eq!(matched[0].title, "Show.S01E01.eng.srt");
        assert_eq!(matched[1].file_index, 3);
        assert_eq!(matched[1].language.as_deref(), Some("spa"));
        assert_eq!(matched[1].codec, "webvtt");
    }

    #[test]
    fn sole_video_matches_all_supported_subtitle_files() {
        let files = vec![
            file(0, "Movie.2024.mkv"),
            file(1, "Subs/English.srt"),
            file(2, "Subs/Japanese.ass"),
            file(3, "Extras/notes.txt"),
        ];
        let matched = matching(&files, 0);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].language.as_deref(), Some("eng"));
        assert_eq!(matched[1].language.as_deref(), Some("jpn"));
    }
}
