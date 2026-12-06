use std::collections::HashMap;

use super::bytes::ByteReader;
use super::ebml::{Element, child_value, children, element_at, unsigned};

const SEGMENT: u64 = 0x1853_8067;
const SEEK_HEAD: u64 = 0x114d_9b74;
const SEEK: u64 = 0x4dbb;
const SEEK_ID: u64 = 0x53ab;
const SEEK_POSITION: u64 = 0x53ac;
const INFO: u64 = 0x1549_a966;
const TIMESTAMP_SCALE: u64 = 0x2a_d7b1;
const TRACKS: u64 = 0x1654_ae6b;
const TRACK_ENTRY: u64 = 0xae;
const TRACK_NUMBER: u64 = 0xd7;
const TRACK_TYPE: u64 = 0x83;
const VIDEO_TRACK: u64 = 1;
const CUES: u64 = 0x1c53_bb6b;
const CUE_POINT: u64 = 0xbb;
const CUE_TIME: u64 = 0xb3;
const CUE_TRACK_POSITIONS: u64 = 0xb7;
const CUE_TRACK: u64 = 0xf7;
const HEAD_BYTES: u64 = 64 * 1024;
const HEADER_BYTES: u64 = 12;
const MAX_ELEMENT_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_TIMESTAMP_SCALE: u64 = 1_000_000;

pub async fn keyframes(reader: &ByteReader<'_>) -> Result<Vec<f64>, String> {
    let head = reader.read(0, HEAD_BYTES).await?;
    let positions = seek_positions(&head);
    let tracks_offset = positions
        .get(&TRACKS)
        .copied()
        .ok_or_else(|| format!("No seek entry for element {TRACKS:x}"))?;
    let cues_offset = positions
        .get(&CUES)
        .copied()
        .ok_or_else(|| format!("No seek entry for element {CUES:x}"))?;
    let info_offset = positions.get(&INFO).copied();

    let (tracks_data, info_data, cues_data) = tokio::try_join!(
        read_or_slice(reader, &head, tracks_offset),
        async {
            match info_offset {
                Some(offset) => read_or_slice(reader, &head, offset).await.map(Some),
                None => Ok(None),
            }
        },
        read_or_slice(reader, &head, cues_offset),
    )?;

    let (tracks, tracks_root) = tracks_data;
    let track = video_track(&tracks, tracks_root).ok_or("No video track")?;
    let scale = info_data
        .and_then(|(info, root)| child_value(&info, root, TIMESTAMP_SCALE))
        .unwrap_or(DEFAULT_TIMESTAMP_SCALE);
    let (cues, cues_root) = cues_data;
    let mut times = cue_times(&cues, cues_root, track);
    times.sort_unstable();
    times.dedup();
    Ok(times
        .into_iter()
        .map(|time| (time as f64) * (scale as f64) / 1e9)
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .collect())
}

async fn read_or_slice(reader: &ByteReader<'_>, head: &[u8], offset: u64) -> Result<(Vec<u8>, Element), String> {
    if let Some(sliced) = slice_element(head, offset) {
        return Ok(sliced);
    }
    read_element(reader, offset).await
}

fn slice_element(head: &[u8], offset: u64) -> Option<(Vec<u8>, Element)> {
    let position = usize::try_from(offset).ok()?;
    if position >= head.len() {
        return None;
    }
    let element = element_at(head, position)?;
    if element.end == usize::MAX || element.end > head.len() {
        return None;
    }
    let bytes = head[element.start..element.end].to_vec();
    let root = Element {
        id: element.id,
        start: 0,
        end: bytes.len(),
    };
    Some((bytes, root))
}

async fn read_element(reader: &ByteReader<'_>, offset: u64) -> Result<(Vec<u8>, Element), String> {
    let header = reader.read(offset, HEADER_BYTES).await?;
    let element = element_at(&header, 0).ok_or("Invalid Matroska element")?;
    if element.end == usize::MAX {
        return Err("Matroska element has unknown size".to_owned());
    }
    let size = element.end.saturating_sub(element.start);
    if size > MAX_ELEMENT_BYTES {
        return Err(format!("Matroska element exceeds size limit ({size} bytes)"));
    }
    let body_offset = offset
        .checked_add(element.start as u64)
        .ok_or_else(|| "Matroska element offset overflow".to_owned())?;
    let bytes = reader.read(body_offset, size as u64).await?;
    let root = Element {
        id: element.id,
        start: 0,
        end: bytes.len(),
    };
    Ok((bytes, root))
}

fn seek_positions(head: &[u8]) -> HashMap<u64, u64> {
    let mut positions = HashMap::new();
    let Some(segment) = element_at(head, 0)
        .and_then(|header| element_at(head, header.end))
        .filter(|segment| segment.id == SEGMENT)
    else {
        return positions;
    };
    for seek_head in children(head, segment).into_iter().filter(|element| element.id == SEEK_HEAD) {
        for seek in children(head, seek_head).into_iter().filter(|element| element.id == SEEK) {
            if let (Some(id), Some(position)) = (child_value(head, seek, SEEK_ID), child_value(head, seek, SEEK_POSITION))
                && let Some(absolute) = (segment.start as u64).checked_add(position)
            {
                positions.insert(id, absolute);
            }
        }
    }
    positions
}

fn video_track(bytes: &[u8], tracks: Element) -> Option<u64> {
    children(bytes, tracks)
        .into_iter()
        .filter(|element| element.id == TRACK_ENTRY)
        .find(|entry| child_value(bytes, *entry, TRACK_TYPE) == Some(VIDEO_TRACK))
        .and_then(|entry| child_value(bytes, entry, TRACK_NUMBER))
}

fn cue_times(bytes: &[u8], cues: Element, track: u64) -> Vec<u64> {
    children(bytes, cues)
        .into_iter()
        .filter(|element| element.id == CUE_POINT)
        .filter_map(|point| {
            let parts = children(bytes, point);
            let time = parts.iter().find(|element| element.id == CUE_TIME)?;
            let on_track = parts
                .iter()
                .any(|element| element.id == CUE_TRACK_POSITIONS && child_value(bytes, *element, CUE_TRACK) == Some(track));
            on_track.then(|| unsigned(bytes, *time))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::source::SourceInput;

    struct TempFile(PathBuf);

    impl TempFile {
        fn write(label: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("watchit-mkv-{label}-{}.mkv", uuid::Uuid::new_v4().simple()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    struct SeededRng(u64);

    impl SeededRng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
    }

    fn encode_id(id: u64) -> Vec<u8> {
        let bytes = id.to_be_bytes();
        let first_nonzero = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
        bytes[first_nonzero..].to_vec()
    }

    fn encode_size(size: usize) -> Vec<u8> {
        if size < 0x7f {
            vec![0x80 | (size as u8)]
        } else if size < 0x3fff {
            vec![0x40 | ((size >> 8) as u8), (size & 0xff) as u8]
        } else {
            vec![
                0x20 | ((size >> 16) as u8),
                ((size >> 8) & 0xff) as u8,
                (size & 0xff) as u8,
            ]
        }
    }

    fn encode_uint(value: u64) -> Vec<u8> {
        if value == 0 {
            return vec![0];
        }
        let bytes = value.to_be_bytes();
        let first_nonzero = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
        bytes[first_nonzero..].to_vec()
    }

    fn ebml_elem(id: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = encode_id(id);
        out.extend(encode_size(payload.len()));
        out.extend_from_slice(payload);
        out
    }

    fn build_mkv(scale: u64, video_track_num: u64, cues: &[(u64, u64)], pad_before_cues: usize) -> Vec<u8> {
        let ebml_header = ebml_elem(0x1a45_dfa3, &[0x42, 0x86, 0x81, 0x01]);

        let info = ebml_elem(INFO, &ebml_elem(TIMESTAMP_SCALE, &encode_uint(scale)));
        let audio_entry = ebml_elem(
            TRACK_ENTRY,
            &[
                ebml_elem(TRACK_NUMBER, &encode_uint(video_track_num + 1)),
                ebml_elem(TRACK_TYPE, &encode_uint(2)),
            ]
            .concat(),
        );
        let video_entry = ebml_elem(
            TRACK_ENTRY,
            &[
                ebml_elem(TRACK_NUMBER, &encode_uint(video_track_num)),
                ebml_elem(TRACK_TYPE, &encode_uint(VIDEO_TRACK)),
            ]
            .concat(),
        );
        let tracks = ebml_elem(TRACKS, &[audio_entry, video_entry].concat());

        let cue_points: Vec<u8> = cues
            .iter()
            .flat_map(|&(track, time)| {
                let positions = ebml_elem(CUE_TRACK_POSITIONS, &ebml_elem(CUE_TRACK, &encode_uint(track)));
                ebml_elem(CUE_POINT, &[ebml_elem(CUE_TIME, &encode_uint(time)), positions].concat())
            })
            .collect();
        let cues_elem = ebml_elem(CUES, &cue_points);

        let seek_entry = |id: u64, pos: u64| {
            ebml_elem(
                SEEK,
                &[ebml_elem(SEEK_ID, &encode_id(id)), ebml_elem(SEEK_POSITION, &encode_uint(pos))].concat(),
            )
        };

        let mut seek_head_len = 0usize;
        let seek_head = loop {
            let info_pos = seek_head_len as u64;
            let tracks_pos = info_pos + info.len() as u64;
            let cues_pos = tracks_pos + tracks.len() as u64 + pad_before_cues as u64;
            let candidate = ebml_elem(
                SEEK_HEAD,
                &[
                    seek_entry(INFO, info_pos),
                    seek_entry(TRACKS, tracks_pos),
                    seek_entry(CUES, cues_pos),
                ]
                .concat(),
            );
            if candidate.len() == seek_head_len {
                break candidate;
            }
            seek_head_len = candidate.len();
        };

        let mut segment_body = Vec::new();
        segment_body.extend(seek_head);
        segment_body.extend(info);
        segment_body.extend(tracks);
        segment_body.resize(segment_body.len() + pad_before_cues, 0);
        segment_body.extend(cues_elem);

        let mut segment = encode_id(SEGMENT);
        segment.extend([0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        segment.extend(segment_body);

        [ebml_header, segment].concat()
    }

    #[tokio::test]
    async fn parses_in_head_and_out_of_head_cues() {
        let client = reqwest::Client::new();
        for pad in [0, HEAD_BYTES as usize + 128] {
            let mkv = build_mkv(1_000_000, 1, &[(2, 500), (1, 12_000), (1, 0), (1, 6_000), (1, 6_000)], pad);
            let file = TempFile::write("cues", &mkv);
            let input = SourceInput::File(file.0.clone());
            let reader = ByteReader::new(&input, &client);
            let times = keyframes(&reader).await.unwrap();
            assert_eq!(times, vec![0.0, 6.0, 12.0]);
        }
    }

    #[tokio::test]
    async fn property_keyframes_sorted_unique_and_scaled() {
        let client = reqwest::Client::new();
        let mut rng = SeededRng(0xfeed_face_1234_9999);
        for round in 0..25 {
            let scale = match rng.next_u64() % 3 {
                0 => 1_000_000,
                1 => 500_000,
                _ => 2_000_000,
            };
            let video_track = (rng.next_u64() % 3) + 1;
            let count = (rng.next_u64() % 40) as usize + 1;
            let mut cues = Vec::with_capacity(count);
            for _ in 0..count {
                let track = if rng.next_u64().is_multiple_of(4) { video_track + 1 } else { video_track };
                let tick = rng.next_u64() % 200_000;
                cues.push((track, tick));
            }
            let pad = if round % 2 == 0 { 0 } else { HEAD_BYTES as usize + 64 };
            let mkv = build_mkv(scale, video_track, &cues, pad);
            let file = TempFile::write(&format!("prop-{round}"), &mkv);
            let input = SourceInput::File(file.0.clone());
            let reader = ByteReader::new(&input, &client);
            let times = keyframes(&reader).await.unwrap();

            let mut expected: Vec<u64> = cues
                .iter()
                .filter(|(track, _)| *track == video_track)
                .map(|(_, tick)| *tick)
                .collect();
            expected.sort_unstable();
            expected.dedup();
            assert_eq!(times.len(), expected.len());
            for window in times.windows(2) {
                assert!(window[0] < window[1]);
            }
            for (actual, tick) in times.iter().zip(expected.iter()) {
                let expected_seconds = (*tick as f64) * (scale as f64) / 1e9;
                assert!((actual - expected_seconds).abs() < 1e-9);
            }
        }
    }
}
