use watchit_core::{AppError, AppResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedMagnet {
    pub info_hash: String,
    pub trackers: Vec<String>,
    pub name: Option<String>,
}

pub fn magnet(info_hash: &str, trackers: &[String]) -> String {
    let mut url = format!("magnet:?xt=urn:btih:{info_hash}");
    for tracker in trackers {
        url.push_str("&tr=");
        url.push_str(&percent_encode(tracker));
    }
    url
}

pub fn parse_magnet(uri: &str) -> AppResult<ParsedMagnet> {
    let trimmed = uri.trim();
    let query = trimmed
        .strip_prefix("magnet:?")
        .ok_or_else(|| AppError::bad_request("Magnet link must start with magnet:?."))?;
    let mut info_hash: Option<String> = None;
    let mut trackers: Vec<String> = Vec::new();
    let mut name: Option<String> = None;
    for pair in query.split('&') {
        let Some((key, raw_value)) = pair.split_once('=') else {
            continue;
        };
        let decoded = percent_decode(raw_value);
        match key {
            "xt" => {
                if let Some(hash) = extract_btih(&decoded) {
                    info_hash = Some(hash);
                }
            }
            "tr" => {
                let tracker = decoded.trim();
                if !tracker.is_empty() && !trackers.iter().any(|existing| existing == tracker) {
                    trackers.push(tracker.to_owned());
                }
            }
            "dn" => {
                let display = decoded.trim();
                if !display.is_empty() {
                    name = Some(display.to_owned());
                }
            }
            _ => {}
        }
    }
    let info_hash = info_hash.ok_or_else(|| AppError::bad_request("Magnet link is missing a valid btih info hash."))?;
    Ok(ParsedMagnet {
        info_hash,
        trackers,
        name,
    })
}

fn extract_btih(value: &str) -> Option<String> {
    let raw = value
        .strip_prefix("urn:btih:")
        .or_else(|| value.strip_prefix("URN:BTIH:"))?
        .trim();
    if raw.len() == 40 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(raw.to_ascii_lowercase());
    }
    if raw.len() == 32 {
        return decode_base32_btih(raw);
    }
    None
}

fn decode_base32_btih(input: &str) -> Option<String> {
    let mut bits: u32 = 0;
    let mut bit_count: u8 = 0;
    let mut out = Vec::with_capacity(20);
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u32::from(value);
        bit_count += 5;
        if bit_count >= 8 {
            bit_count -= 8;
            out.push(((bits >> bit_count) & 0xFF) as u8);
        }
    }
    if out.len() != 20 {
        return None;
    }
    let mut hex = String::with_capacity(40);
    for byte in out {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Some(hex)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                if let (Some(high), Some(low)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    out.push((high << 4) | low);
                    index += 3;
                } else {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_magnet;

    #[test]
    fn parses_hex_and_base32_magnets_with_trackers_and_display_name() {
        let hex_uri = "magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=Big+Buck+Bunny&tr=udp%3A%2F%2Ftracker.example%3A1337%2Fannounce&tr=udp%3A%2F%2Ftracker.example%3A1337%2Fannounce";
        let parsed = parse_magnet(hex_uri).unwrap();
        assert_eq!(parsed.info_hash, "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(parsed.name.as_deref(), Some("Big Buck Bunny"));
        assert_eq!(parsed.trackers, vec!["udp://tracker.example:1337/announce"]);

        let base32_uri = "magnet:?xt=urn:btih:AERUKZ43I2P24AERUKZ43I2P24AERUKZ";
        let parsed_b32 = parse_magnet(base32_uri).unwrap();
        assert_eq!(parsed_b32.info_hash.len(), 40);
        assert!(parsed_b32.info_hash.bytes().all(|byte| byte.is_ascii_hexdigit()));

        assert!(parse_magnet("https://example.com").is_err());
        assert!(parse_magnet("magnet:?dn=NoHash").is_err());
    }
}
