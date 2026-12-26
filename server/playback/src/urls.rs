use crate::source::SourceRef;

pub const EXTERNAL_SUBTITLE_FETCH_PATH: &str = "/api/playback/subtitles/external/fetch";

pub fn tokenized(path: &str, token: &str) -> String {
    format!("{path}?token={token}")
}

pub fn tokenized_external_fetch_url(raw_url: &str, token: &str) -> String {
    let parsed = reqwest::Url::parse_with_params(
        &format!("http://localhost{EXTERNAL_SUBTITLE_FETCH_PATH}"),
        &[("url", raw_url), ("token", token)],
    )
    .expect("valid external subtitle fetch url");
    format!("{}?{}", parsed.path(), parsed.query().unwrap_or_default())
}

pub fn sidecar_extension(codec: &str) -> &'static str {
    match codec {
        "subrip" => "srt",
        "ass" => "ass",
        "ssa" => "ssa",
        _ => "vtt",
    }
}

pub fn raw_path(source: &SourceRef) -> String {
    format!("/api/torrents/{}/{}/raw", source.info_hash, source.file_index)
}

pub fn session_prefix(session: &str) -> String {
    format!("/api/playback/sessions/{session}/")
}
