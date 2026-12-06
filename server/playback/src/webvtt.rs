const CP1252_EXTRA: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
    '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return decode_utf8_or_cp1252(rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, u16::from_be_bytes);
    }
    decode_utf8_or_cp1252(bytes)
}

pub fn normalize_webvtt(bytes: &[u8]) -> String {
    let text = normalize_newlines(&decode_text(bytes));
    let trimmed = text.trim_start_matches('\n');
    if trimmed.starts_with("WEBVTT") {
        let mut out = trimmed.to_owned();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        return out;
    }
    let mut out = String::with_capacity(trimmed.len() + 9);
    out.push_str("WEBVTT\n\n");
    out.push_str(trimmed);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn srt_to_webvtt(bytes: &[u8]) -> String {
    let text = normalize_newlines(&decode_text(bytes));
    let mut out = String::with_capacity(text.len() + 16);
    out.push_str("WEBVTT\n\n");
    for line in text.lines() {
        if let Some(converted) = convert_srt_timing(line) {
            out.push_str(&converted);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn decode_utf8_or_cp1252(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&byte| decode_cp1252_byte(byte)).collect(),
    }
}

fn decode_cp1252_byte(byte: u8) -> char {
    match byte {
        0x80..=0x9F => CP1252_EXTRA[(byte - 0x80) as usize],
        other => char::from(other),
    }
}

fn decode_utf16(bytes: &[u8], decode: fn([u8; 2]) -> u16) -> String {
    let units = bytes.chunks_exact(2).map(|pair| decode([pair[0], pair[1]]));
    char::decode_utf16(units)
        .map(|decoded| decoded.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn convert_srt_timing(line: &str) -> Option<String> {
    let (left, right) = line.split_once("-->")?;
    let start = normalize_timestamp(left.trim())?;
    let right_trimmed = right.trim_start();
    let (end_token, settings) = match right_trimmed.find(char::is_whitespace) {
        Some(position) => (&right_trimmed[..position], &right_trimmed[position..]),
        None => (right_trimmed, ""),
    };
    let end = normalize_timestamp(end_token)?;
    Some(format!("{start} --> {end}{settings}"))
}

fn normalize_timestamp(token: &str) -> Option<String> {
    let normalized = token.replace(',', ".");
    let mut parts = normalized.split(':');
    let first = parts.next()?;
    let second = parts.next()?;
    match parts.next() {
        Some(third) if parts.next().is_none() => {
            if digits_only(first) && digits_only(second) && valid_seconds(third) {
                Some(normalized)
            } else {
                None
            }
        }
        None => {
            if digits_only(first) && valid_seconds(second) {
                Some(normalized)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn digits_only(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_seconds(value: &str) -> bool {
    match value.split_once('.') {
        Some((whole, frac)) => digits_only(whole) && digits_only(frac),
        None => digits_only(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            self.0
        }
    }

    #[test]
    fn converts_utf8_bom_crlf_srt_to_webvtt() {
        let mut raw = vec![0xEF, 0xBB, 0xBF];
        raw.extend_from_slice(b"1\r\n00:00:01,250 --> 00:00:04,500\r\nHello, world!\r\n\r\n");
        let vtt = srt_to_webvtt(&raw);
        assert_eq!(vtt, "WEBVTT\n\n1\n00:00:01.250 --> 00:00:04.500\nHello, world!\n\n");
    }

    #[test]
    fn decodes_cp1252_and_utf16_subtitles_cleanly() {
        let cp1252 = b"1\n00:00:01,000 --> 00:00:02,000\nCaf\xE9 \x80 \x93 \x94\n";
        let vtt = srt_to_webvtt(cp1252);
        assert!(vtt.contains("Caf\u{00E9} \u{20AC} \u{201C} \u{201D}"));
        assert!(vtt.contains("00:00:01.000 --> 00:00:02.000"));

        let mut utf16le = vec![0xFF, 0xFE];
        for unit in "1\r\n00:01:02,345 --> 00:01:05,000\r\nHi\r\n".encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        let vtt_utf16 = srt_to_webvtt(&utf16le);
        assert!(vtt_utf16.starts_with("WEBVTT\n\n"));
        assert!(vtt_utf16.contains("00:01:02.345 --> 00:01:05.000"));
        assert!(!vtt_utf16.contains('\r'));
    }

    #[test]
    fn normalize_webvtt_preserves_or_adds_header() {
        assert_eq!(normalize_webvtt(b"WEBVTT\r\n\r\n00:00:01.000 --> 00:00:02.000\r\nHi"), "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n");
        assert_eq!(normalize_webvtt(b"00:00:01.000 --> 00:00:02.000\nHi\n"), "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n");
    }

    #[test]
    fn property_arbitrary_bytes_always_produce_valid_webvtt_header_without_cr() {
        let mut rng = Rng(0x50B7_171E_0000_0001);
        for _ in 0..256 {
            let len = (rng.next() as usize) % 256;
            let mut bytes = Vec::with_capacity(len);
            for _ in 0..len {
                bytes.push((rng.next() & 0xFF) as u8);
            }
            let srt = srt_to_webvtt(&bytes);
            assert!(srt.starts_with("WEBVTT\n\n"));
            assert!(!srt.contains('\r'));

            let vtt = normalize_webvtt(&bytes);
            assert!(vtt.starts_with("WEBVTT"));
            assert!(!vtt.contains('\r'));
        }
    }
}
