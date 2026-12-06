use std::io::SeekFrom;

use axum::http::{StatusCode, header};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::source::SourceInput;

pub struct ByteReader<'a> {
    input: &'a SourceInput,
    client: &'a reqwest::Client,
}

impl<'a> ByteReader<'a> {
    pub fn new(input: &'a SourceInput, client: &'a reqwest::Client) -> Self {
        Self { input, client }
    }

    pub async fn read(&self, start: u64, length: u64) -> Result<Vec<u8>, String> {
        if length == 0 {
            return Ok(Vec::new());
        }
        match self.input {
            SourceInput::Url(url) => self.read_url(url, start, length).await,
            SourceInput::File(path) => {
                let mut file = tokio::fs::File::open(path).await.map_err(|error| error.to_string())?;
                file.seek(SeekFrom::Start(start)).await.map_err(|error| error.to_string())?;
                let capacity = usize::try_from(length).unwrap_or(0).min(1024 * 1024);
                let mut bytes = Vec::with_capacity(capacity);
                file.take(length).read_to_end(&mut bytes).await.map_err(|error| error.to_string())?;
                Ok(bytes)
            }
        }
    }

    async fn read_url(&self, url: &str, start: u64, length: u64) -> Result<Vec<u8>, String> {
        let end = start
            .checked_add(length - 1)
            .ok_or_else(|| "Range end overflow".to_owned())?;
        let range = format!("bytes={start}-{end}");
        let response = self
            .client
            .get(url)
            .header(header::RANGE, range)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if response.status() != StatusCode::PARTIAL_CONTENT {
            return Err(format!("Range request failed with {}", response.status()));
        }
        Ok(response.bytes().await.map_err(|error| error.to_string())?.to_vec())
    }
}
