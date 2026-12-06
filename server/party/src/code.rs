use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::{EndpointAddr, EndpointId, RelayUrl};
use serde::{Deserialize, Serialize};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 6;
const INVITE_PREFIX: &str = "WP1-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub short_code: String,
    pub secret: String,
    pub endpoint_id: EndpointId,
    pub relay_url: Option<RelayUrl>,
}

#[derive(Serialize, Deserialize)]
struct InvitePayload {
    c: String,
    k: String,
    e: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    r: Option<String>,
}

fn crockford_char(ch: char) -> Option<char> {
    match ch.to_ascii_uppercase() {
        'I' | 'L' => Some('1'),
        'O' => Some('0'),
        c if CROCKFORD.contains(&(c as u8)) => Some(c),
        _ => None,
    }
}

pub fn generate_short_code() -> String {
    let bytes = rand::random::<[u8; CODE_LEN]>();
    let mut raw = String::with_capacity(CODE_LEN + 1);
    for (index, byte) in bytes.into_iter().enumerate() {
        if index == 3 {
            raw.push('-');
        }
        raw.push(CROCKFORD[(byte as usize) & 31] as char);
    }
    raw
}

pub fn generate_secret() -> String {
    let bytes = rand::random::<[u8; 12]>();
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn normalize_short_code(input: &str) -> Option<String> {
    let mut normalized = String::with_capacity(CODE_LEN);
    for ch in input.trim().chars() {
        if ch == '-' || ch == ' ' {
            continue;
        }
        normalized.push(crockford_char(ch)?);
    }
    if normalized.len() != CODE_LEN {
        return None;
    }
    Some(format!("{}-{}", &normalized[..3], &normalized[3..]))
}

pub fn is_invite_code(input: &str) -> bool {
    input.trim().starts_with(INVITE_PREFIX)
}

impl Invite {
    pub fn from_addr(short_code: String, secret: String, addr: &EndpointAddr) -> Self {
        let relay_url = addr.relay_urls().next().cloned();
        Self {
            short_code,
            secret,
            endpoint_id: addr.id,
            relay_url,
        }
    }

    pub fn endpoint_addr(&self) -> EndpointAddr {
        let mut addr = EndpointAddr::new(self.endpoint_id);
        if let Some(relay_url) = &self.relay_url {
            addr = addr.with_relay_url(relay_url.clone());
        }
        addr
    }

    pub fn encode(&self) -> String {
        let payload = InvitePayload {
            c: self.short_code.clone(),
            k: self.secret.clone(),
            e: self.endpoint_id.to_string(),
            r: self.relay_url.as_ref().map(ToString::to_string),
        };
        let bytes = serde_json::to_vec(&payload).expect("invite payload serializes");
        format!("{INVITE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn decode(input: &str) -> Option<Self> {
        let encoded = input.trim().strip_prefix(INVITE_PREFIX)?;
        let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
        let payload: InvitePayload = serde_json::from_slice(&bytes).ok()?;
        let short_code = normalize_short_code(&payload.c)?;
        if payload.k.is_empty() {
            return None;
        }
        let endpoint_id: EndpointId = payload.e.parse().ok()?;
        let relay_url = match payload.r {
            Some(url) => Some(url.parse::<RelayUrl>().ok()?),
            None => None,
        };
        Some(Self {
            short_code,
            secret: payload.k,
            endpoint_id,
            relay_url,
        })
    }
}
