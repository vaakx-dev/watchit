use std::io::SeekFrom;
use std::path::Path;

use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const EXTENSION: &str = ".mp4";
const HEADER_BOXES: [&[u8; 4]; 2] = [b"ftyp", b"moov"];

pub fn segment_name(index: usize) -> String {
    format!("{index}{EXTENSION}")
}

pub fn segment_index(name: &str) -> Option<usize> {
    name.strip_suffix(EXTENSION)?.parse().ok()
}

pub fn segment_pattern() -> String {
    format!("%d{EXTENSION}")
}

pub async fn read_init(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path).await?;
    let total = file.metadata().await?.len();
    let length = header_length(&mut file, total).await?;
    if length == 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Missing MP4 init header."));
    }
    let mut init = vec![0; length as usize];
    file.seek(SeekFrom::Start(0)).await?;
    file.read_exact(&mut init).await?;
    Ok(init)
}

pub async fn open_media(path: &Path) -> std::io::Result<(File, u64)> {
    let mut file = File::open(path).await?;
    let total = file.metadata().await?.len();
    let start = header_length(&mut file, total).await?;
    file.seek(SeekFrom::Start(start)).await?;
    Ok((file, total - start))
}

async fn header_length(file: &mut File, total: u64) -> std::io::Result<u64> {
    let mut offset = 0_u64;
    loop {
        if offset >= total {
            return Ok(total);
        }
        file.seek(SeekFrom::Start(offset)).await?;
        let mut header = [0; 16];
        file.read_exact(&mut header[..8]).await?;
        let kind = &header[4..8];
        if !HEADER_BOXES.iter().any(|name| name.as_slice() == kind) {
            return Ok(offset);
        }
        let raw_size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
        let size = match raw_size {
            0 => total - offset,
            1 => {
                file.read_exact(&mut header[8..16]).await?;
                let extended = u64::from_be_bytes(header[8..16].try_into().expect("eight bytes"));
                if extended < 16 {
                    return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Malformed MP4 extended box."));
                }
                extended
            }
            size if size < 8 => {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Malformed MP4 box."));
            }
            size => u64::from(size),
        };
        let next = offset
            .checked_add(size)
            .filter(|next| *next <= total)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "MP4 box exceeds file size."))?;
        offset = next;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct TempFile(PathBuf);

    impl TempFile {
        fn write(label: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("watchit-frag-{label}-{}.mp4", uuid::Uuid::new_v4().simple()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = (8 + payload.len()) as u32;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn mp4_box_64(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = (16 + payload.len()) as u64;
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(&1_u32.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[tokio::test]
    async fn splits_init_and_media_boxes_cleanly() {
        let ftyp = mp4_box(b"ftyp", b"isom\0\0\0\0");
        let moov = mp4_box_64(b"moov", b"moov-body");
        let moof = mp4_box(b"moof", b"moof-body");
        let mdat = mp4_box(b"mdat", b"media-payload");
        let expected_init = [ftyp.as_slice(), moov.as_slice()].concat();
        let expected_media = [moof.as_slice(), mdat.as_slice()].concat();
        let file = TempFile::write("split", &[expected_init.as_slice(), expected_media.as_slice()].concat());

        let init = read_init(&file.0).await.unwrap();
        assert_eq!(init, expected_init);

        let (mut media_file, length) = open_media(&file.0).await.unwrap();
        assert_eq!(length, expected_media.len() as u64);
        let mut actual_media = Vec::new();
        media_file.read_to_end(&mut actual_media).await.unwrap();
        assert_eq!(actual_media, expected_media);
    }

    #[tokio::test]
    async fn rejects_malformed_box_sizes_without_panicking() {
        let mut bad_extended = Vec::new();
        bad_extended.extend_from_slice(&1_u32.to_be_bytes());
        bad_extended.extend_from_slice(b"ftyp");
        bad_extended.extend_from_slice(&12_u64.to_be_bytes());
        let file = TempFile::write("bad-ext", &bad_extended);
        assert!(read_init(&file.0).await.is_err());

        let mut oversized = Vec::new();
        oversized.extend_from_slice(&999_u32.to_be_bytes());
        oversized.extend_from_slice(b"ftyp");
        oversized.extend_from_slice(b"isom");
        let file = TempFile::write("oversized", &oversized);
        assert!(open_media(&file.0).await.is_err());

        let no_init = mp4_box(b"moof", b"only-media");
        let file = TempFile::write("no-init", &no_init);
        assert!(read_init(&file.0).await.is_err());
    }
}
