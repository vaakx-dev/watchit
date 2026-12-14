use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;
use watchit_core::{AppError, AppResult};

use super::media::{AudioStream, Chapter, DolbyVision, Media, SubtitleKind, SubtitleStream, Transfer, VideoStream};
use crate::ffmpeg::Tools;
use crate::source::SourceInput;

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const URL_PROBE_SIZE: &str = "2000000";
const URL_ANALYZE_DURATION: &str = "2000000";
const TEXT_SUBTITLES: [&str; 7] = ["subrip", "ass", "ssa", "webvtt", "mov_text", "text", "microdvd"];
const IMAGE_SUBTITLES: [&str; 4] = ["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "xsub"];

#[derive(Deserialize)]
struct Output {
    format: Option<Format>,
    #[serde(default)]
    streams: Vec<Stream>,
    #[serde(default)]
    chapters: Vec<RawChapter>,
}

#[derive(Deserialize)]
struct RawChapter {
    start_time: Option<String>,
    end_time: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Format {
    format_name: Option<String>,
    start_time: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
    index: u32,
    codec_type: Option<String>,
    codec_name: Option<String>,
    pix_fmt: Option<String>,
    bits_per_raw_sample: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    color_transfer: Option<String>,
    duration: Option<String>,
    channels: Option<u32>,
    #[serde(default)]
    disposition: HashMap<String, i64>,
    #[serde(default)]
    tags: HashMap<String, String>,
    #[serde(default)]
    side_data_list: Vec<SideData>,
}

#[derive(Deserialize)]
struct SideData {
    side_data_type: Option<String>,
    dv_bl_signal_compatibility_id: Option<u32>,
}

#[derive(Clone, Copy)]
enum ProbeDepth {
    Fast,
    Full,
}

pub async fn probe(tools: &Tools, input: &SourceInput) -> AppResult<Media> {
    if matches!(input, SourceInput::Url(_)) {
        let fast = run_probe(tools, input, ProbeDepth::Fast).await?;
        if fast.video.is_some() {
            return Ok(fast);
        }
    }
    run_probe(tools, input, ProbeDepth::Full).await
}

fn probe_args(input: &SourceInput, depth: ProbeDepth) -> Vec<String> {
    let mut args = vec!["-v".to_owned(), "error".to_owned()];
    if matches!(depth, ProbeDepth::Fast) {
        args.extend([
            "-probesize".to_owned(),
            URL_PROBE_SIZE.to_owned(),
            "-analyzeduration".to_owned(),
            URL_ANALYZE_DURATION.to_owned(),
        ]);
    }
    args.extend([
        "-show_format".to_owned(),
        "-show_streams".to_owned(),
        "-show_chapters".to_owned(),
        "-of".to_owned(),
        "json".to_owned(),
        input.ffmpeg_input(),
    ]);
    args
}

async fn run_probe(tools: &Tools, input: &SourceInput, depth: ProbeDepth) -> AppResult<Media> {
    let mut command = tools.ffprobe();
    command.args(probe_args(input, depth));
    let output = tokio::time::timeout(PROBE_TIMEOUT, command.output())
        .await
        .map_err(|_| AppError::new(axum::http::StatusCode::GATEWAY_TIMEOUT, "Timed out reading the video."))?
        .map_err(AppError::internal)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            format!("Could not read the video: {}", stderr.trim()),
        ));
    }
    let parsed: Output = serde_json::from_slice(&output.stdout).map_err(AppError::internal)?;
    Ok(media(parsed))
}

fn media(output: Output) -> Media {
    let format = output.format;
    let formats = format
        .as_ref()
        .and_then(|format| format.format_name.as_deref())
        .unwrap_or_default()
        .split(',')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    let start = format.as_ref().and_then(|format| seconds(format.start_time.as_deref())).unwrap_or(0.0);
    let duration = format
        .as_ref()
        .and_then(|format| seconds(format.duration.as_deref()))
        .filter(|duration| *duration > 0.0)
        .or_else(|| stream_duration(&output.streams));
    let streams = &output.streams;
    let video = of_type(streams, "video")
        .filter(|stream| !flag(stream, "attached_pic"))
        .min_by_key(|stream| !flag(stream, "default"))
        .map(video_stream);
    Media {
        formats,
        start,
        duration,
        video,
        audio: of_type(streams, "audio").map(audio_stream).collect(),
        subtitles: of_type(streams, "subtitle").map(subtitle_stream).collect(),
        chapters: output.chapters.iter().filter_map(chapter).collect(),
    }
}

fn chapter(raw: &RawChapter) -> Option<Chapter> {
    let start_secs = seconds(raw.start_time.as_deref())?;
    let end_secs = seconds(raw.end_time.as_deref())?;
    if start_secs < 0.0 || end_secs <= start_secs {
        return None;
    }
    let title = raw
        .tags
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("title"))
        .map(|(_, value)| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    Some(Chapter {
        title,
        start_secs,
        end_secs,
    })
}

fn of_type<'a>(streams: &'a [Stream], kind: &'a str) -> impl Iterator<Item = &'a Stream> {
    streams.iter().filter(move |stream| stream.codec_type.as_deref() == Some(kind))
}

fn video_stream(stream: &Stream) -> VideoStream {
    let pixel_format = stream.pix_fmt.clone().unwrap_or_default();
    VideoStream {
        index: stream.index,
        codec: codec(stream),
        bit_depth: bit_depth(stream, &pixel_format),
        pixel_format,
        width: stream.width.unwrap_or(0),
        height: stream.height.unwrap_or(0),
        frame_rate: rate(stream.avg_frame_rate.as_deref()).or_else(|| rate(stream.r_frame_rate.as_deref())),
        transfer: transfer(stream.color_transfer.as_deref()),
        dolby_vision: dolby_vision(stream),
    }
}

fn audio_stream(stream: &Stream) -> AudioStream {
    AudioStream {
        index: stream.index,
        codec: codec(stream),
        channels: stream.channels.unwrap_or(2),
        language: tag(stream, "language"),
        title: tag(stream, "title"),
        default: flag(stream, "default"),
    }
}

fn subtitle_stream(stream: &Stream) -> SubtitleStream {
    let codec = codec(stream);
    let kind = if TEXT_SUBTITLES.contains(&codec.as_str()) {
        SubtitleKind::Text
    } else if IMAGE_SUBTITLES.contains(&codec.as_str()) {
        SubtitleKind::Image
    } else {
        SubtitleKind::Other
    };
    SubtitleStream {
        index: stream.index,
        codec,
        kind,
        language: tag(stream, "language"),
        title: tag(stream, "title"),
        default: flag(stream, "default"),
    }
}

fn codec(stream: &Stream) -> String {
    stream.codec_name.clone().unwrap_or_default()
}

fn flag(stream: &Stream, name: &str) -> bool {
    stream.disposition.get(name).is_some_and(|value| *value != 0)
}

fn tag(stream: &Stream, name: &str) -> Option<String> {
    stream
        .tags
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .filter(|value| !value.is_empty() && value != "und")
}

fn seconds(value: Option<&str>) -> Option<f64> {
    value?.parse::<f64>().ok().filter(|seconds| seconds.is_finite())
}

fn stream_duration(streams: &[Stream]) -> Option<f64> {
    streams
        .iter()
        .filter_map(|stream| {
            seconds(stream.duration.as_deref())
                .or_else(|| tag(stream, "DURATION").as_deref().and_then(hms_seconds))
                .filter(|duration| *duration > 0.0)
        })
        .reduce(f64::max)
}

fn hms_seconds(value: &str) -> Option<f64> {
    let mut parts = value.trim().split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let secs: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let total = hours * 3600.0 + minutes * 60.0 + secs;
    (total.is_finite() && total > 0.0).then_some(total)
}

fn rate(value: Option<&str>) -> Option<f64> {
    let (numerator, denominator) = value?.split_once('/')?;
    let rate = numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?;
    (rate.is_finite() && rate > 0.0).then_some(rate)
}

fn bit_depth(stream: &Stream, pixel_format: &str) -> u32 {
    if let Some(bits) = stream.bits_per_raw_sample.as_deref().and_then(|bits| bits.parse().ok()) {
        return bits;
    }
    if pixel_format.contains("12") {
        12
    } else if pixel_format.contains("10") {
        10
    } else {
        8
    }
}

fn transfer(value: Option<&str>) -> Transfer {
    match value {
        Some("smpte2084") => Transfer::Pq,
        Some("arib-std-b67") => Transfer::Hlg,
        _ => Transfer::Sdr,
    }
}

fn dolby_vision(stream: &Stream) -> Option<DolbyVision> {
    let record = stream
        .side_data_list
        .iter()
        .find(|side| side.side_data_type.as_deref() == Some("DOVI configuration record"))?;
    let base = match record.dv_bl_signal_compatibility_id {
        Some(1 | 6) => Some(Transfer::Pq),
        Some(2) => Some(Transfer::Sdr),
        Some(4) => Some(Transfer::Hlg),
        _ => None,
    };
    Some(DolbyVision { base })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json_with_mkv_stream_duration_fallback_and_hdr() {
        let json = r#"{
            "format": { "format_name": "matroska,webm", "start_time": "0.000000" },
            "streams": [
                {
                    "index": 0,
                    "codec_type": "video",
                    "codec_name": "mjpeg",
                    "disposition": { "attached_pic": 1 }
                },
                {
                    "index": 1,
                    "codec_type": "video",
                    "codec_name": "hevc",
                    "pix_fmt": "yuv420p10le",
                    "width": 3840,
                    "height": 2160,
                    "avg_frame_rate": "24000/1001",
                    "color_transfer": "smpte2084",
                    "disposition": { "default": 1 },
                    "tags": { "DURATION": "01:02:03.500000000" },
                    "side_data_list": [
                        { "side_data_type": "DOVI configuration record", "dv_bl_signal_compatibility_id": 1 }
                    ]
                },
                {
                    "index": 2,
                    "codec_type": "audio",
                    "codec_name": "eac3",
                    "channels": 6,
                    "disposition": { "default": 1 },
                    "tags": { "language": "eng", "title": "Surround" }
                },
                {
                    "index": 3,
                    "codec_type": "subtitle",
                    "codec_name": "subrip",
                    "tags": { "language": "und" }
                },
                {
                    "index": 4,
                    "codec_type": "subtitle",
                    "codec_name": "hdmv_pgs_subtitle"
                }
            ],
            "chapters": [
                { "start_time": "0.000000", "end_time": "90.000000", "tags": { "title": "Opening" } },
                { "start_time": "90.000000", "end_time": "90.000000", "tags": { "title": "Zero Length" } },
                { "start_time": "3600.000000", "end_time": "3723.500000", "tags": { "TITLE": "End Credits" } }
            ]
        }"#;
        let parsed: Output = serde_json::from_str(json).unwrap();
        let parsed = media(parsed);
        assert_eq!(parsed.formats, vec!["matroska", "webm"]);
        assert!((parsed.duration.unwrap() - 3723.5).abs() < 1e-6);
        assert_eq!(parsed.chapters.len(), 2);
        assert_eq!(parsed.chapters[0].title.as_deref(), Some("Opening"));
        assert_eq!(parsed.chapters[0].end_secs, 90.0);
        assert_eq!(parsed.chapters[1].title.as_deref(), Some("End Credits"));
        let video = parsed.video.expect("video stream");
        assert_eq!(video.index, 1);
        assert_eq!(video.bit_depth, 10);
        assert_eq!(video.transfer, Transfer::Pq);
        assert_eq!(video.displayed_transfer(), Some(Transfer::Pq));
        assert_eq!(video.hdr_label(), Some("DV"));
        assert_eq!(parsed.audio.len(), 1);
        assert_eq!(parsed.audio[0].language.as_deref(), Some("eng"));
        assert_eq!(parsed.subtitles.len(), 2);
        assert_eq!(parsed.subtitles[0].kind, SubtitleKind::Text);
        assert_eq!(parsed.subtitles[0].language, None);
        assert_eq!(parsed.subtitles[1].kind, SubtitleKind::Image);
    }

    #[test]
    fn empty_format_name_produces_empty_formats_list() {
        let parsed: Output = serde_json::from_str(r#"{"format": {"format_name": ""}, "streams": []}"#).unwrap();
        assert!(media(parsed).formats.is_empty());
    }
}
