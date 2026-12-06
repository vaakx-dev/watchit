#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Element {
    pub id: u64,
    pub start: usize,
    pub end: usize,
}

fn vint(bytes: &[u8], position: usize, keep_marker: bool) -> Option<(u64, usize)> {
    let first = *bytes.get(position)?;
    if first == 0 {
        return None;
    }
    let length = first.leading_zeros() as usize + 1;
    let tail = bytes.get(position + 1..position + length)?;
    let head = if keep_marker {
        u64::from(first)
    } else {
        u64::from(first) & (0xff_u64 >> length)
    };
    Some((tail.iter().fold(head, |value, byte| (value << 8) | u64::from(*byte)), length))
}

fn is_unknown_size(size: u64, length: usize) -> bool {
    size == (1_u64 << (7 * length)) - 1
}

pub fn element_at(bytes: &[u8], position: usize) -> Option<Element> {
    let (id, id_length) = vint(bytes, position, true)?;
    let (size, size_length) = vint(bytes, position + id_length, false)?;
    let start = position + id_length + size_length;
    let end = if is_unknown_size(size, size_length) {
        usize::MAX
    } else {
        start.saturating_add(usize::try_from(size).ok()?)
    };
    Some(Element { id, start, end })
}

pub fn children(bytes: &[u8], parent: Element) -> Vec<Element> {
    let end = parent.end.min(bytes.len());
    let mut found = Vec::new();
    let mut position = parent.start;
    while position < end {
        let Some(element) = element_at(bytes, position) else { break };
        if element.end <= position {
            break;
        }
        found.push(element);
        position = element.end;
    }
    found
}

pub fn unsigned(bytes: &[u8], element: Element) -> u64 {
    let Some(slice) = bytes.get(element.start..element.end.min(bytes.len())) else {
        return 0;
    };
    slice
        .iter()
        .fold(0_u64, |value, byte| value.wrapping_shl(8) | u64::from(*byte))
}

pub fn child_value(bytes: &[u8], parent: Element, id: u64) -> Option<u64> {
    children(bytes, parent)
        .into_iter()
        .find(|element| element.id == id)
        .map(|element| unsigned(bytes, element))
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
    }

    #[test]
    fn parses_known_and_unknown_size_elements() {
        let known = [0x18, 0x53, 0x80, 0x67, 0x84, 1, 2, 3, 4];
        let element = element_at(&known, 0).unwrap();
        assert_eq!(element.id, 0x1853_8067);
        assert_eq!(element.start, 5);
        assert_eq!(element.end, 9);

        let unknown = [0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        let segment = element_at(&unknown, 0).unwrap();
        assert_eq!(segment.id, 0x1853_8067);
        assert_eq!(segment.start, 12);
        assert_eq!(segment.end, usize::MAX);
    }

    #[test]
    fn property_arbitrary_bytes_never_panic() {
        let mut rng = SeededRng(0xeb01_cafe_1234_5678);
        for _ in 0..200 {
            let len = (rng.next_u64() % 128) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
            for offset in 0..=len.min(8) {
                if let Some(element) = element_at(&bytes, offset) {
                    let _ = unsigned(&bytes, element);
                    let kids = children(&bytes, element);
                    for kid in kids {
                        assert!(kid.start <= kid.end);
                        let _ = unsigned(&bytes, kid);
                    }
                }
            }
        }
    }
}
