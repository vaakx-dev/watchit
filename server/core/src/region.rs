use std::fmt;

use axum::http::{HeaderMap, header};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Region([u8; 2]);

impl Region {
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || !bytes[1].is_ascii_alphabetic() {
            return None;
        }
        Some(Self([bytes[0].to_ascii_uppercase(), bytes[1].to_ascii_uppercase()]))
    }

    pub fn from_locale(tag: &str) -> Option<Self> {
        let mut parts = tag.trim().split(['-', '_']).filter(|part| !part.is_empty());
        let _language = parts.next()?;
        for part in parts {
            if part.len() == 1 {
                break;
            }
            if part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                return Self::parse(part);
            }
        }
        None
    }

    pub fn from_accept_language(header_value: &str) -> Option<Self> {
        let mut candidates: Vec<(f32, usize, Self)> = Vec::new();
        for (index, item) in header_value.split(',').enumerate() {
            let mut segments = item.trim().split(';');
            let Some(tag) = segments.next().map(str::trim).filter(|tag| !tag.is_empty()) else {
                continue;
            };
            let mut quality = 1.0f32;
            for param in segments {
                let Some((key, value)) = param.split_once('=') else {
                    continue;
                };
                if key.trim().eq_ignore_ascii_case("q")
                    && let Ok(parsed) = value.trim().parse::<f32>()
                    && parsed.is_finite()
                {
                    quality = parsed;
                }
            }
            if quality <= 0.0 {
                continue;
            }
            if let Some(region) = Self::from_locale(tag) {
                candidates.push((quality, index, region));
            }
        }
        candidates.sort_by(|left, right| right.0.total_cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        candidates.first().map(|(_, _, region)| *region)
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("ascii region")
    }
}

impl fmt::Display for Region {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Region {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Region {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("invalid region code"))
    }
}

pub fn effective_region(viewer: crate::Viewer, headers: &HeaderMap) -> Option<Region> {
    viewer.region.or_else(|| {
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok())
            .and_then(Region::from_accept_language)
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{Region, effective_region};
    use crate::Viewer;

    #[test]
    fn parses_iso_region_and_accept_language() {
        assert_eq!(Region::parse("au").map(|region| region.as_str().to_owned()), Some("AU".into()));
        assert_eq!(Region::parse("US").map(|region| region.as_str().to_owned()), Some("US".into()));
        assert_eq!(Region::parse("AUS"), None);
        assert_eq!(Region::parse("12"), None);

        assert_eq!(Region::from_accept_language("en-AU,en;q=0.9"), Region::parse("AU"));
        assert_eq!(Region::from_accept_language("en;q=0.5, en-GB;q=0.9"), Region::parse("GB"));
        assert_eq!(Region::from_accept_language("en-US;q=0, en-AU;q=0.8"), Region::parse("AU"));
        assert_eq!(Region::from_accept_language("en, fr;q=0.8"), None);
    }

    #[test]
    fn stops_locale_scan_at_bcp47_extension_singletons() {
        assert_eq!(Region::from_locale("en-u-ca-gregory"), None);
        assert_eq!(Region::from_locale("en-t-de-d0-ascii"), None);
        assert_eq!(Region::from_locale("en-x-us"), None);
        assert_eq!(Region::from_locale("zh-Hant-TW-u-ca-roc"), Region::parse("TW"));
        assert_eq!(Region::from_accept_language("en-u-ca-gregory, fr-CA;q=0.8"), Region::parse("CA"));
    }

    #[test]
    fn viewer_region_overrides_accept_language() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
        let persisted = Viewer {
            profile: 1,
            admin: true,
            region: Region::parse("AU"),
        };
        assert_eq!(effective_region(persisted, &headers), Region::parse("AU"));

        let unset = Viewer {
            profile: 1,
            admin: true,
            region: None,
        };
        assert_eq!(effective_region(unset, &headers), Region::parse("US"));
    }
}
