use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export_to = "torrents/")]
pub enum Resolution {
    #[serde(rename = "2160p")]
    Uhd,
    #[serde(rename = "1440p")]
    Qhd,
    #[serde(rename = "1080p")]
    FullHd,
    #[serde(rename = "720p")]
    Hd,
    #[serde(rename = "480p")]
    Sd,
    #[serde(rename = "360p")]
    Low,
}

impl Resolution {
    pub fn label(self) -> &'static str {
        match self {
            Self::Uhd => "2160p",
            Self::Qhd => "1440p",
            Self::FullHd => "1080p",
            Self::Hd => "720p",
            Self::Sd => "480p",
            Self::Low => "360p",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub enum Hdr {
    #[serde(rename = "DV")]
    DolbyVision,
    #[serde(rename = "HDR10+")]
    Hdr10Plus,
    #[serde(rename = "HDR10")]
    Hdr10,
    #[serde(rename = "HLG")]
    Hlg,
}

impl Hdr {
    pub fn label(self) -> &'static str {
        match self {
            Self::DolbyVision => "DV",
            Self::Hdr10Plus => "HDR10+",
            Self::Hdr10 => "HDR10",
            Self::Hlg => "HLG",
        }
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid release regex")
}

static UHD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b4k\b|(?:^|[^\d])2160[pi]\b|\b3840x\d{4}\b|\buhd\b"));
static QHD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b2k\b|(?:^|[^\d])1440[pi]\b|\b2560x\d{3,4}\b|\bqhd\b"));
static FULL_HD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)(?:^|[^\d])1080[pi]\b|\b1920x\d{3,4}\b|\bfhd\b"));
static HD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)(?:^|[^\d])720[pi]\b|\b1280x\d{3}\b"));
static SD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)(?:^|[^\d])(480|576)[pi]\b"));
static LOW: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)(?:^|[^\d])(360|240|144)[pi]\b"));

static DOLBY_VISION: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(dv|dovi|dolby[ .]?v(ision)?)\b"));
static DV_PROFILE_5: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(dv|dovi|dolby[ .]?v(ision)?)[ ._-]*p(rofile)?[ ._-]?5\b|\bprofile[ ._-]?5\b"));
static DV_FALLBACK_PROFILE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)\b(dv|dovi|dolby[ .]?v(ision)?)[ ._-]*p(rofile)?[ ._-]?[78]\b|\bprofile[ ._-]?[78]\b"));
static HDR10_PLUS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bhdr10(\+|p(lus)?\b)"));
static HDR10: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bhdr(10)?\b"));
static HLG: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bhlg\b"));
static WEB_SOURCE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bweb[ ._-]?(dl|rip)?\b"));
static HULU: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bhulu\b"));

static HEVC: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b[xh][ .-]?265\b|\bhevc\b"));
static AVC: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b[xh][ .-]?264\b|\bavc\b"));
static AV1: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bav1\b"));
static VP9: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bvp9\b"));
static XVID: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(xvid|divx)\b"));
static MPEG2: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\bmpeg-?2\b"));

static REMUX: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)remux"));
static DISC_IMAGE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)\.iso$|\b(iso|bdmv|bd25|bd50|bd66|bd100)\b|\bcomplete[ .-]+(uhd[ .-]+)?blu-?ray\b"));
static CAM: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b(cam|camrip|hdcam|ts|hdts|telesync|tc|telecine|scr|screener|dvdscr)\b"));
static THREE_D: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\b3d\b"));

pub fn resolution(text: &str) -> Option<Resolution> {
    [
        (&UHD, Resolution::Uhd),
        (&QHD, Resolution::Qhd),
        (&FULL_HD, Resolution::FullHd),
        (&HD, Resolution::Hd),
        (&SD, Resolution::Sd),
        (&LOW, Resolution::Low),
    ]
    .into_iter()
    .find(|(pattern, _)| pattern.is_match(text))
    .map(|(_, resolution)| resolution)
}

pub fn hdr(text: &str) -> Vec<Hdr> {
    let mut found = Vec::new();
    if DOLBY_VISION.is_match(text) {
        found.push(Hdr::DolbyVision);
    }
    if HDR10_PLUS.is_match(text) {
        found.push(Hdr::Hdr10Plus);
    }
    if HDR10.is_match(&HDR10_PLUS.replace_all(text, " ")) {
        found.push(Hdr::Hdr10);
    }
    if HLG.is_match(text) {
        found.push(Hdr::Hlg);
    }
    found
}

pub fn dolby_vision_without_fallback(text: &str, hdr: &[Hdr]) -> bool {
    if hdr != [Hdr::DolbyVision] {
        return false;
    }
    if DV_PROFILE_5.is_match(text) {
        return true;
    }
    WEB_SOURCE.is_match(text) && !HULU.is_match(text) && !DV_FALLBACK_PROFILE.is_match(text)
}

pub fn codec(text: &str) -> Option<&'static str> {
    [
        (&HEVC, "HEVC"),
        (&AVC, "AVC"),
        (&AV1, "AV1"),
        (&VP9, "VP9"),
        (&XVID, "XviD"),
        (&MPEG2, "MPEG-2"),
    ]
    .into_iter()
    .find(|(pattern, _)| pattern.is_match(text))
    .map(|(_, name)| name)
}

pub fn is_remux(text: &str) -> bool {
    REMUX.is_match(text)
}

pub fn is_disc_image(text: &str) -> bool {
    DISC_IMAGE.is_match(text)
}

fn without_video_extension(text: &str) -> &str {
    match text.rsplit_once('.') {
        Some((stem, ext)) if crate::release::files::is_video(&format!("f.{ext}")) => stem,
        _ => text,
    }
}

pub fn is_cam(text: &str) -> bool {
    CAM.is_match(without_video_extension(text))
}

pub fn is_3d(text: &str) -> bool {
    THREE_D.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpeg_ts_extension_is_not_flagged_as_cam() {
        assert!(!is_cam("Show.S01E01.1080p.WEB-DL.ts"));
        assert!(is_cam("Movie.2024.1080p.HDTS.mkv"));
        assert!(is_cam("Movie.2024.TS.x264.mkv"));
        assert!(is_cam("Movie.2024.HDCAM.mp4"));
    }

    #[test]
    fn detects_dolby_vision_fallback_profiles_accurately() {
        let dv_only = hdr("Movie.2024.2160p.WEB-DL.DV.HEVC");
        assert!(dolby_vision_without_fallback("Movie.2024.2160p.WEB-DL.DV.HEVC", &dv_only));
        assert!(!dolby_vision_without_fallback("Movie.2024.2160p.WEB-DL.DV.P8.HEVC", &dv_only));
        assert!(dolby_vision_without_fallback("Movie.2024.2160p.BluRay.DV.Profile.5.HEVC", &dv_only));
        let dv_hdr = hdr("Movie.2024.2160p.WEB-DL.DV.HDR10.HEVC");
        assert!(!dolby_vision_without_fallback("Movie.2024.2160p.WEB-DL.DV.HDR10.HEVC", &dv_hdr));
    }

    #[test]
    fn resolution_respects_digit_boundaries() {
        assert_eq!(resolution("Movie.2024.1080p.WEB-DL"), Some(Resolution::FullHd));
        assert_eq!(resolution("Movie.121080p.WEB-DL"), None);
        assert_eq!(resolution("Movie.21600p.WEB-DL"), None);
        assert_eq!(resolution("Movie.2160p.UHD.BluRay"), Some(Resolution::Uhd));
    }
}
