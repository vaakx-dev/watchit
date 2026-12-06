pub const SEGMENT_SECONDS: f64 = 6.0;
const SHORTEST_TAIL: f64 = 1.0;

#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub start: f64,
    pub duration: f64,
}

pub fn gop_frames(frame_rate: f64) -> u32 {
    (SEGMENT_SECONDS * frame_rate).ceil() as u32
}

pub fn equal_segments(duration: f64, length: f64) -> Vec<Segment> {
    if !duration.is_finite() || duration <= 0.0 || !length.is_finite() || length <= 0.0 {
        return Vec::new();
    }
    let mut lengths = vec![length; (duration / length).floor() as usize];
    let remainder = duration - lengths.len() as f64 * length;
    match lengths.last_mut() {
        Some(last) if remainder < SHORTEST_TAIL => *last += remainder,
        _ if remainder > 0.0 => lengths.push(remainder),
        _ => {}
    }
    from_lengths(lengths)
}

pub fn keyframe_segments(keyframes: &[f64], duration: f64) -> Vec<Segment> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let last_valid = keyframes.iter().copied().filter(|time| time.is_finite() && *time >= 0.0).fold(0.0, f64::max);
    let total = duration.max(last_valid);
    let mut lengths = Vec::new();
    let mut last_cut = 0.0;
    let mut desired_cut = SEGMENT_SECONDS;
    for keyframe in keyframes.iter().copied().filter(|time| time.is_finite()) {
        if keyframe >= desired_cut {
            lengths.push(keyframe - last_cut);
            last_cut = keyframe;
            desired_cut = last_cut + SEGMENT_SECONDS;
        }
    }
    if total > last_cut {
        lengths.push(total - last_cut);
    }
    from_lengths(lengths)
}

fn from_lengths(lengths: Vec<f64>) -> Vec<Segment> {
    let mut start = 0.0;
    lengths
        .into_iter()
        .map(|duration| {
            let segment = Segment { start, duration };
            start += duration;
            segment
        })
        .collect()
}

pub fn segment_at(segments: &[Segment], seconds: f64) -> usize {
    segments.iter().rposition(|segment| segment.start <= seconds).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SeededRng(u64);

    impl SeededRng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }

        fn next_f64(&mut self) -> f64 {
            (self.next_u64() >> 11) as f64 / ((1_u64 << 53) as f64)
        }
    }

    #[test]
    fn keyframe_segments_does_not_burst_tiny_segments_after_long_gop() {
        let keyframes = [0.0, 20.0, 21.0, 22.0, 23.0, 24.0, 26.5, 33.0];
        let segments = keyframe_segments(&keyframes, 36.0);
        let durations: Vec<f64> = segments.iter().map(|segment| segment.duration).collect();
        assert_eq!(durations, vec![20.0, 6.5, 6.5, 3.0]);
    }

    #[test]
    fn property_segment_timelines_are_strictly_monotonic_and_contiguous() {
        let mut rng = SeededRng(0x5e6a_7b8c_9d0e_1f2a);
        for _ in 0..100 {
            let duration = 0.25 + rng.next_f64() * 7200.0;
            let equal = equal_segments(duration, SEGMENT_SECONDS);
            assert_timeline(&equal, duration);

            let count = (rng.next_u64() % 200) as usize;
            let mut time = 0.0;
            let mut keyframes = Vec::with_capacity(count);
            for _ in 0..count {
                time += rng.next_f64() * 15.0;
                if time < duration {
                    keyframes.push(time);
                }
            }
            let keyed = keyframe_segments(&keyframes, duration);
            assert_timeline(&keyed, duration);
            for segment in &keyed[..keyed.len().saturating_sub(1)] {
                assert!(segment.duration >= SEGMENT_SECONDS - 1e-9);
            }
        }
    }

    fn assert_timeline(segments: &[Segment], expected_total: f64) {
        assert!(!segments.is_empty());
        assert_eq!(segments[0].start, 0.0);
        let mut cursor = 0.0;
        for (index, segment) in segments.iter().enumerate() {
            assert!(segment.duration > 0.0);
            assert!((segment.start - cursor).abs() < 1e-6);
            assert_eq!(segment_at(segments, segment.start + segment.duration * 0.5), index);
            cursor += segment.duration;
        }
        assert!((cursor - expected_total).abs() < 1e-5);
        assert_eq!(segment_at(segments, -5.0), 0);
        assert_eq!(segment_at(segments, f64::NAN), 0);
        assert_eq!(segment_at(segments, expected_total + 100.0), segments.len() - 1);
    }
}
