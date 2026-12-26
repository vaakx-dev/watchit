use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{HeaderMap, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult, Db};

use crate::store::{self, LocalDevice};

const TAILSCALE_PROBE_TIMEOUT: Duration = Duration::from_millis(1500);
pub const PAIRING_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub v: u8,
    pub id: String,
    pub name: String,
    pub token: String,
    #[serde(default)]
    pub lan: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<String>,
}

impl PairingPayload {
    pub fn encode(&self) -> AppResult<String> {
        let json = serde_json::to_vec(self).map_err(AppError::internal)?;
        Ok(URL_SAFE_NO_PAD.encode(json))
    }

    pub fn decode(code: &str) -> AppResult<Self> {
        let trimmed = code.trim();
        let bytes = URL_SAFE_NO_PAD
            .decode(trimmed)
            .map_err(|_| AppError::bad_request("Invalid pairing code encoding."))?;
        let payload: Self = serde_json::from_slice(&bytes)
            .map_err(|_| AppError::bad_request("Invalid pairing code payload."))?;
        if payload.v != PAIRING_VERSION {
            return Err(AppError::bad_request("Unsupported pairing code version."));
        }
        if payload.token.trim().is_empty() {
            return Err(AppError::bad_request("Pairing code is missing a token."));
        }
        Ok(payload)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairingInfo {
    pub device_id: String,
    pub device_name: String,
    pub port: u16,
    pub lan_urls: Vec<String>,
    pub tailscale_url: Option<String>,
    pub pairing_code: String,
    pub qr_payload: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PingResponse {
    pub device_id: String,
    pub device_name: String,
    pub version: String,
}

#[derive(Serialize, Deserialize)]
pub struct Enrollment {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Credential {
    pub token: String,
}

pub async fn enroll(client: &reqwest::Client, db: &Db, url: &str, code: &str) -> AppResult<String> {
    let device = db.run(|conn| store::ensure_device(conn)).await?;
    let response = client.post(format!("{url}/api/pairing/enroll"))
        .bearer_auth(code)
        .json(&Enrollment { id: device.device_id, name: device.device_name })
        .timeout(Duration::from_secs(10))
        .send().await.map_err(|_| AppError::bad_gateway("Could not reach the PC to pair."))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(AppError::bad_request("The PC rejected this pairing code. Copy a new code from PC Settings."));
    }
    if !response.status().is_success() {
        return Err(AppError::bad_gateway("Could not pair. Check that Watchit is up to date on the PC."));
    }
    let credential: Credential = response.json().await.map_err(|_| AppError::bad_gateway("Invalid pairing response."))?;
    Ok(credential.token)
}

pub fn detect_lan_urls(listen: SocketAddr) -> Vec<String> {
    let port = listen.port();
    let probe_addr = SocketAddr::from(([0, 0, 0, 0], port));
    watchit_remote::address::lan(probe_addr)
        .into_iter()
        .map(|entry| format!("http://{}:{port}", entry.ip))
        .collect()
}

pub async fn detect_tailscale_url(listen: SocketAddr) -> Option<String> {
    let probed = tokio::time::timeout(TAILSCALE_PROBE_TIMEOUT, watchit_remote::tailscale::probe(listen))
        .await
        .ok()?;
    let port = listen.port();
    if probed.sharing == watchit_remote::Sharing::On
        && let Some(name) = probed.name
    {
        return Some(format!("https://{name}"));
    }
    if let Some(ip) = probed.ip {
        return Some(format!("http://{ip}:{port}"));
    }
    probed.name.map(|name| format!("http://{name}:{port}"))
}

pub async fn build_info(db: &Db, listen: SocketAddr) -> AppResult<PairingInfo> {
    let lan_urls = detect_lan_urls(listen);
    let (device_result, tailscale_url) = tokio::join!(
        db.run(|conn| store::ensure_fresh_pairing_token(conn)),
        detect_tailscale_url(listen),
    );
    let device: LocalDevice = device_result?;
    let payload = PairingPayload {
        v: PAIRING_VERSION,
        id: device.device_id.clone(),
        name: device.device_name.clone(),
        token: device.pairing_token,
        lan: lan_urls.clone(),
        ts: tailscale_url.clone(),
    };
    let encoded = payload.encode()?;
    Ok(PairingInfo {
        device_id: device.device_id,
        device_name: device.device_name,
        port: listen.port(),
        lan_urls,
        tailscale_url,
        pairing_code: encoded.clone(),
        qr_payload: encoded,
    })
}

pub fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))?;
    let trimmed = token.trim();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

pub fn normalize_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if !parsed.has_host() || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    if !matches!(parsed.path(), "" | "/") {
        return None;
    }
    Some(parsed.as_str().trim_end_matches('/').to_owned())
}
