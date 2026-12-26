mod browser;
mod reasons;
mod target;

use axum::http::StatusCode;
use watchit_core::{AppError, AppResult};

use crate::api::{ClientProfile, CreateSession, Mode, Player};
use crate::ffmpeg::Encoders;
use crate::probe::{AudioStream, Media, SubtitleKind};
pub use reasons::Reason;
pub use target::VideoTarget;

#[derive(Clone, Copy, Debug)]
pub enum VideoPlan {
    Copy,
    Encode(VideoTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioPlan {
    Copy,
    Aac,
}

#[derive(Clone, Debug)]
pub struct Decision {
    pub mode: Mode,
    pub reasons: Vec<Reason>,
    pub video: Option<VideoPlan>,
    pub audio: Option<(u32, AudioPlan)>,
    pub burn_in: Option<u32>,
}

pub fn decide(media: &Media, request: &CreateSession, encoders: Encoders) -> AppResult<Decision> {
    let client = &request.client;
    if client.player == Player::Mpv {
        return Ok(Decision {
            mode: Mode::Direct,
            reasons: Vec::new(),
            video: None,
            audio: None,
            burn_in: None,
        });
    }
    let audio = chosen_audio(media, request.audio_track)?;
    let burn_in = chosen_burn_in(media, request.subtitle_track)?;
    let mut reasons = browser::container_reasons(media, audio, client);
    if let Some(video) = &media.video {
        reasons.extend(browser::video_reasons(video, client));
    }
    if let Some(audio) = audio {
        reasons.extend(browser::audio_reasons(media, audio, client));
    }
    if burn_in.is_some() {
        reasons.push(Reason::SubtitleCodecNotSupported);
    }
    if reasons.is_empty() {
        return Ok(Decision {
            mode: Mode::Direct,
            reasons,
            video: None,
            audio: None,
            burn_in: None,
        });
    }
    let audio = audio.map(|audio| (audio.index, audio_plan(audio, client)));
    let copies_video = media
        .video
        .as_ref()
        .is_none_or(|video| browser::HLS_VIDEO_CODECS.contains(&video.codec.as_str()));
    if copies_video && reasons.iter().all(|reason| reason.allows_video_copy()) {
        let mode = if audio.is_some_and(|(_, plan)| plan == AudioPlan::Aac) {
            Mode::Audio
        } else {
            Mode::Remux
        };
        return Ok(Decision {
            mode,
            reasons,
            video: media.video.as_ref().map(|_| VideoPlan::Copy),
            audio,
            burn_in,
        });
    }
    if !copies_video && !reasons.contains(&Reason::VideoCodecNotSupported) {
        reasons.push(Reason::VideoCodecNotSupported);
    }
    let video = media
        .video
        .as_ref()
        .map(|video| VideoPlan::Encode(target::video_target(video, client, encoders, burn_in.is_some())));
    Ok(Decision {
        mode: Mode::Transcode,
        reasons,
        video,
        audio,
        burn_in,
    })
}

fn audio_plan(audio: &AudioStream, client: &ClientProfile) -> AudioPlan {
    if browser::hls_copies_audio(audio, client) {
        AudioPlan::Copy
    } else {
        AudioPlan::Aac
    }
}

fn chosen_audio(media: &Media, requested: Option<u32>) -> AppResult<Option<&AudioStream>> {
    match requested {
        Some(index) => media
            .audio(index)
            .map(Some)
            .ok_or_else(|| AppError::bad_request(format!("No audio track {index}."))),
        None => Ok(media.default_audio()),
    }
}

fn chosen_burn_in(media: &Media, requested: Option<u32>) -> AppResult<Option<u32>> {
    let Some(index) = requested else { return Ok(None) };
    if index >= crate::external::FIRST_INDEX {
        return Ok(None);
    }
    let subtitle = media
        .subtitle(index)
        .ok_or_else(|| AppError::bad_request(format!("No subtitle track {index}.")))?;
    match subtitle.kind {
        SubtitleKind::Image if media.video.is_some() => Ok(Some(index)),
        SubtitleKind::Image | SubtitleKind::Other => Err(AppError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Subtitle track {index} can't be shown."),
        )),
        SubtitleKind::Text => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{DolbyVision, SubtitleStream, Transfer, VideoStream};
    use crate::source::SourceRef;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            self.0
        }

        fn range(&mut self, bound: usize) -> usize {
            (self.next() as usize) % bound
        }

        fn boolean(&mut self) -> bool {
            self.next() & 1 == 1
        }
    }

    fn browser_client() -> ClientProfile {
        ClientProfile {
            player: Player::Browser,
            containers: vec!["mp4".into(), "webm".into()],
            video_codecs: vec!["h264".into(), "hevc".into(), "vp9".into()],
            audio_codecs: vec!["aac".into(), "opus".into()],
            hdr: false,
            max_height: 1080,
        }
    }

    fn request_for(client: ClientProfile, audio_track: Option<u32>, subtitle_track: Option<u32>) -> CreateSession {
        CreateSession {
            title_id: "title-1".into(),
            source: SourceRef {
                info_hash: "0123456789abcdef0123456789abcdef01234567".into(),
                file_index: 0,
            },
            client,
            start_seconds: None,
            audio_track,
            subtitle_track,
        }
    }

    fn sample_video(codec: &str) -> VideoStream {
        VideoStream {
            index: 0,
            codec: codec.into(),
            pixel_format: "yuv420p".into(),
            bit_depth: 8,
            width: 1920,
            height: 1080,
            frame_rate: Some(24.0),
            transfer: Transfer::Sdr,
            dolby_vision: None,
        }
    }

    fn sample_audio(index: u32, codec: &str, default: bool) -> AudioStream {
        AudioStream {
            index,
            codec: codec.into(),
            channels: 2,
            language: Some("eng".into()),
            title: None,
            default,
        }
    }

    fn sample_media(formats: &[&str], video: Option<VideoStream>, audio: Vec<AudioStream>, subtitles: Vec<SubtitleStream>) -> Media {
        Media {
            formats: formats.iter().map(|format| (*format).to_owned()).collect(),
            start: 0.0,
            duration: Some(120.0),
            video,
            audio,
            subtitles,
            chapters: Vec::new(),
        }
    }

    #[test]
    fn mpv_always_plays_direct_without_reasons() {
        let media = sample_media(
            &["matroska"],
            Some(VideoStream {
                codec: "vc1".into(),
                bit_depth: 10,
                width: 3840,
                height: 2160,
                transfer: Transfer::Pq,
                ..sample_video("vc1")
            }),
            vec![sample_audio(1, "dts", true)],
            Vec::new(),
        );
        let client = ClientProfile {
            player: Player::Mpv,
            containers: Vec::new(),
            video_codecs: Vec::new(),
            audio_codecs: Vec::new(),
            hdr: false,
            max_height: 720,
        };
        let decision = decide(&media, &request_for(client, Some(99), Some(99)), Encoders::default()).unwrap();
        assert_eq!(decision.mode, Mode::Direct);
        assert!(decision.reasons.is_empty());
        assert!(decision.video.is_none());
        assert!(decision.audio.is_none());
        assert!(decision.burn_in.is_none());
    }

    #[test]
    fn browser_selects_direct_remux_audio_and_transcode() {
        let client = browser_client();
        let encoders = Encoders {
            h264_nvenc: true,
            hevc_nvenc: true,
            tonemap_cuda: true,
        };

        let mp4 = sample_media(&["mp4"], Some(sample_video("h264")), vec![sample_audio(1, "aac", true)], Vec::new());
        let direct = decide(&mp4, &request_for(client.clone(), None, None), encoders).unwrap();
        assert_eq!(direct.mode, Mode::Direct);

        let mkv_aac = sample_media(
            &["matroska"],
            Some(sample_video("h264")),
            vec![sample_audio(1, "aac", true)],
            Vec::new(),
        );
        let remux = decide(&mkv_aac, &request_for(client.clone(), None, None), encoders).unwrap();
        assert_eq!(remux.mode, Mode::Remux);
        assert!(matches!(remux.video, Some(VideoPlan::Copy)));
        assert_eq!(remux.audio, Some((1, AudioPlan::Copy)));

        let mkv_dts = sample_media(
            &["matroska"],
            Some(sample_video("h264")),
            vec![sample_audio(1, "dts", true)],
            Vec::new(),
        );
        let audio = decide(&mkv_dts, &request_for(client.clone(), None, None), encoders).unwrap();
        assert_eq!(audio.mode, Mode::Audio);
        assert!(matches!(audio.video, Some(VideoPlan::Copy)));
        assert_eq!(audio.audio, Some((1, AudioPlan::Aac)));

        let mkv_vp9 = sample_media(
            &["matroska"],
            Some(sample_video("vp9")),
            vec![sample_audio(1, "dts", true)],
            Vec::new(),
        );
        let transcode = decide(&mkv_vp9, &request_for(client, None, None), encoders).unwrap();
        assert_eq!(transcode.mode, Mode::Transcode);
        assert!(matches!(transcode.video, Some(VideoPlan::Encode(_))));
        assert!(transcode.reasons.contains(&Reason::VideoCodecNotSupported));
    }

    #[test]
    fn matroska_with_webm_codecs_direct_plays_on_webm_browser() {
        let media = sample_media(
            &["matroska"],
            Some(sample_video("vp9")),
            vec![sample_audio(1, "opus", true)],
            Vec::new(),
        );
        let decision = decide(&media, &request_for(browser_client(), None, None), Encoders::default()).unwrap();
        assert_eq!(decision.mode, Mode::Direct);
    }

    #[test]
    fn subtitle_burn_in_and_invalid_track_errors() {
        let media = sample_media(
            &["mp4"],
            Some(sample_video("h264")),
            vec![sample_audio(1, "aac", true)],
            vec![
                SubtitleStream {
                    index: 2,
                    codec: "subrip".into(),
                    kind: SubtitleKind::Text,
                    language: Some("eng".into()),
                    title: None,
                    default: false,
                },
                SubtitleStream {
                    index: 3,
                    codec: "hdmv_pgs_subtitle".into(),
                    kind: SubtitleKind::Image,
                    language: Some("eng".into()),
                    title: None,
                    default: false,
                },
                SubtitleStream {
                    index: 4,
                    codec: "unknown".into(),
                    kind: SubtitleKind::Other,
                    language: None,
                    title: None,
                    default: false,
                },
            ],
        );

        let text = decide(&media, &request_for(browser_client(), None, Some(2)), Encoders::default()).unwrap();
        assert_eq!(text.mode, Mode::Direct);
        assert!(text.burn_in.is_none());

        let image = decide(&media, &request_for(browser_client(), None, Some(3)), Encoders::default()).unwrap();
        assert_eq!(image.mode, Mode::Transcode);
        assert_eq!(image.burn_in, Some(3));
        assert!(image.reasons.contains(&Reason::SubtitleCodecNotSupported));

        assert!(decide(&media, &request_for(browser_client(), None, Some(4)), Encoders::default()).is_err());
        assert!(decide(&media, &request_for(browser_client(), Some(99), None), Encoders::default()).is_err());
        assert!(decide(&media, &request_for(browser_client(), None, Some(99)), Encoders::default()).is_err());
    }

    #[test]
    fn property_browser_decisions_preserve_mode_and_target_invariants() {
        let mut rng = Rng(0xDEC1_DE5E_ED00_0001);
        let containers = ["mp4", "matroska", "webm", "avi"];
        let video_codecs = ["h264", "hevc", "vp9", "av1", "mpeg2video"];
        let pixel_formats = ["yuv420p", "yuvj420p", "yuv420p10le", "yuv444p"];
        let audio_codecs = ["aac", "ac3", "eac3", "opus", "dts", "flac"];
        let heights = [480_u32, 720, 1080, 2160];

        for _ in 0..256 {
            let format = containers[rng.range(containers.len())];
            let video = if rng.range(8) == 0 {
                None
            } else {
                let codec = video_codecs[rng.range(video_codecs.len())];
                let pixel_format = pixel_formats[rng.range(pixel_formats.len())];
                let bit_depth = if pixel_format.contains("10") { 10 } else { 8 };
                let height = heights[rng.range(heights.len())];
                let width = height * 16 / 9;
                let transfer = match rng.range(3) {
                    0 => Transfer::Sdr,
                    1 => Transfer::Pq,
                    _ => Transfer::Hlg,
                };
                let dolby_vision = rng.boolean().then(|| DolbyVision {
                    base: match rng.range(4) {
                        0 => None,
                        1 => Some(Transfer::Sdr),
                        2 => Some(Transfer::Pq),
                        _ => Some(Transfer::Hlg),
                    },
                });
                Some(VideoStream {
                    index: 0,
                    codec: codec.into(),
                    pixel_format: pixel_format.into(),
                    bit_depth,
                    width,
                    height,
                    frame_rate: Some(24.0),
                    transfer,
                    dolby_vision,
                })
            };

            let audio_count = rng.range(3);
            let mut audio = Vec::with_capacity(audio_count);
            for offset in 0..audio_count {
                let codec = audio_codecs[rng.range(audio_codecs.len())];
                audio.push(sample_audio((offset + 1) as u32, codec, offset == 0));
            }
            let audio_track = (!audio.is_empty() && rng.boolean()).then(|| audio[rng.range(audio.len())].index);

            let mut subtitles = Vec::new();
            let mut subtitle_track = None;
            if video.is_some() && rng.range(4) == 0 {
                let kind = if rng.boolean() { SubtitleKind::Image } else { SubtitleKind::Text };
                subtitles.push(SubtitleStream {
                    index: 10,
                    codec: if kind == SubtitleKind::Image { "hdmv_pgs_subtitle" } else { "subrip" }.into(),
                    kind,
                    language: Some("eng".into()),
                    title: None,
                    default: false,
                });
                subtitle_track = Some(10);
            }

            let client = ClientProfile {
                player: Player::Browser,
                containers: containers.iter().filter(|_| rng.boolean()).map(|item| (*item).into()).collect(),
                video_codecs: video_codecs.iter().filter(|_| rng.boolean()).map(|item| (*item).into()).collect(),
                audio_codecs: audio_codecs.iter().filter(|_| rng.boolean()).map(|item| (*item).into()).collect(),
                hdr: rng.boolean(),
                max_height: heights[rng.range(heights.len())],
            };
            let encoders = Encoders {
                h264_nvenc: rng.boolean(),
                hevc_nvenc: rng.boolean(),
                tonemap_cuda: rng.boolean(),
            };
            let media = sample_media(&[format], video.clone(), audio, subtitles);
            let decision = decide(&media, &request_for(client.clone(), audio_track, subtitle_track), encoders).unwrap();

            match decision.mode {
                Mode::Direct => {
                    assert!(decision.reasons.is_empty());
                    assert!(decision.video.is_none());
                    assert!(decision.audio.is_none());
                    assert!(decision.burn_in.is_none());
                }
                Mode::Remux => {
                    assert!(!decision.reasons.is_empty());
                    assert!(decision.video.is_none() || matches!(decision.video, Some(VideoPlan::Copy)));
                    assert!(decision.audio.is_none() || matches!(decision.audio, Some((_, AudioPlan::Copy))));
                    assert!(decision.burn_in.is_none());
                }
                Mode::Audio => {
                    assert!(!decision.reasons.is_empty());
                    assert!(decision.video.is_none() || matches!(decision.video, Some(VideoPlan::Copy)));
                    assert!(matches!(decision.audio, Some((_, AudioPlan::Aac))));
                    assert!(decision.burn_in.is_none());
                }
                Mode::Transcode => {
                    assert!(!decision.reasons.is_empty());
                    let Some(VideoPlan::Encode(target)) = decision.video else {
                        panic!("transcode must encode a video stream");
                    };
                    let source_video = video.as_ref().expect("transcode requires video");
                    assert!(target.width >= 2 && target.width % 2 == 0);
                    assert!(target.height >= 2 && target.height % 2 == 0);
                    if target.keep_hdr.is_some() {
                        assert!(client.hdr && encoders.hevc_nvenc && decision.burn_in.is_none());
                        assert!(!target.tonemap);
                    }
                    if source_video.is_hdr() {
                        assert_ne!(target.keep_hdr.is_some(), target.tonemap);
                    } else {
                        assert!(target.keep_hdr.is_none() && !target.tonemap);
                    }
                }
            }
        }
    }

    #[test]
    fn external_subtitle_indices_do_not_fail_or_trigger_burn_in() {
        let media = sample_media(
            &["mp4"],
            Some(sample_video("h264")),
            vec![sample_audio(1, "aac", true)],
            Vec::new(),
        );
        let client = browser_client();
        for index in [crate::external::FIRST_INDEX, crate::external::FIRST_INDEX + 3] {
            let decision = decide(&media, &request_for(client.clone(), None, Some(index)), Encoders::default()).unwrap();
            assert_eq!(decision.mode, Mode::Direct);
            assert!(decision.burn_in.is_none());
        }
        let missing = decide(&media, &request_for(client, None, Some(99)), Encoders::default()).unwrap_err();
        assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn max_height_below_floor_is_clamped_to_minimum_target() {
        let media = sample_media(
            &["mp4"],
            Some(sample_video("h264")),
            vec![sample_audio(1, "aac", true)],
            Vec::new(),
        );
        for tiny in [0, 1, 3, 64] {
            let mut client = browser_client();
            client.max_height = tiny;
            let decision = decide(&media, &request_for(client, None, None), Encoders::default()).unwrap();
            assert_eq!(decision.mode, Mode::Transcode);
            let Some(VideoPlan::Encode(target)) = decision.video else {
                panic!("expected transcode target");
            };
            assert_eq!(target.width, 256);
            assert_eq!(target.height, 144);
        }
    }
}
