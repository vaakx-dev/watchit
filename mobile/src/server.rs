use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::Url;

const CONFIG_FILE: &str = "server.json";

#[derive(Debug, Deserialize, Serialize)]
struct Config {
    url: String,
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(CONFIG_FILE) }
    }

    pub fn load(&self) -> Option<Url> {
        let content = fs::read_to_string(&self.path).ok()?;
        let config: Config = serde_json::from_str(&content).ok()?;
        parse_url(&config.url).ok()
    }

    pub fn save(&self, url: &Url) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let config = Config { url: display_url(url) };
        let payload = serde_json::to_string_pretty(&config).map_err(|err| err.to_string())?;
        fs::write(&self.path, payload).map_err(|err| err.to_string())
    }

    pub fn clear(&self) -> Result<(), String> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }
}

pub fn parse_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Server URL cannot be empty".into());
    }
    let url = Url::parse(trimmed).map_err(|_| "Enter a valid http:// or https:// URL".to_string())?;
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("Server URL must start with http:// or https://".into());
    }
    if !url.has_host() {
        return Err("Server URL must include a host".into());
    }
    Ok(url)
}

pub fn display_url(url: &Url) -> String {
    url.as_str().trim_end_matches('/').to_string()
}
