mod api;
mod cache;
mod decide;
mod external;
mod ffmpeg;
mod hls;
mod keyframes;
mod opensubtitles;
mod probe;
mod routes;
mod segments;
mod service;
mod session;
mod source;
mod subtitles;
mod urls;
mod webvtt;

use ts_rs::{Config, ExportError, TS};

pub use api::{AudioTrack, ClientProfile, CreateSession, Mode, PlaybackSession, Player, Protocol, SubtitleTrack, VideoInfo};
pub use ffmpeg::SOURCE_FFMPEG_DIR;
pub use opensubtitles::{RemoteSubtitle, RemoteSubtitlesResponse};
pub use routes::router;
pub use segments::{SkipSegment, SkipSegmentKind, SkipSegmentSource, SkipSegmentsResponse};
pub use service::Playback;
pub use source::{FilesFuture, SourceFile, SourceFuture, SourceInput, SourceRef, SourceResolver};

pub fn export_types(config: &Config) -> Result<(), ExportError> {
    CreateSession::export_all(config)?;
    PlaybackSession::export_all(config)?;
    SkipSegmentsResponse::export_all(config)?;
    RemoteSubtitlesResponse::export_all(config)
}
