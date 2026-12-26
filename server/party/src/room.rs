use std::time::{SystemTime, UNIX_EPOCH};

use crate::protocol::{IntentAction, Peer, RoomMode, RoomState};

pub const BUFFER_STALL_TIMEOUT_MS: i64 = 15_000;
const MAX_NAME_LEN: usize = 48;
const MAX_TITLE_ID_LEN: usize = 128;
const MAX_INFO_HASH_LEN: usize = 64;

pub struct CreateRoom {
    pub room_id: String,
    pub mode: RoomMode,
    pub invite_code: String,
    pub short_code: String,
    pub host_id: String,
    pub host_name: String,
    pub title_id: Option<String>,
    pub info_hash: Option<String>,
    pub duration: Option<f64>,
    pub anyone_can_control: bool,
    pub now_ms: i64,
}

pub struct MediaUpdate {
    pub title_id: String,
    pub info_hash: Option<String>,
    pub duration: Option<f64>,
}

pub struct Room {
    state: RoomState,
    resume_after_buffer: bool,
    buffer_started_at_ms: Option<i64>,
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn sanitize_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "Guest".to_owned();
    }
    trimmed.chars().take(MAX_NAME_LEN).collect()
}

fn clamp_pos(pos: f64, duration: Option<f64>) -> f64 {
    if !pos.is_finite() || pos < 0.0 {
        return 0.0;
    }
    match duration {
        Some(limit) if limit.is_finite() && limit > 0.0 => pos.min(limit),
        _ => pos,
    }
}

fn clean_duration(duration: Option<f64>) -> Option<f64> {
    duration.filter(|value| value.is_finite() && *value > 0.0)
}

fn clean_title_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_TITLE_ID_LEN || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_owned())
}

fn clean_info_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_INFO_HASH_LEN || !trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

impl Room {
    pub fn new(config: CreateRoom) -> Self {
        let host = Peer {
            id: config.host_id.clone(),
            name: sanitize_name(&config.host_name),
            waiting: false,
            pos: 0.0,
        };
        let state = RoomState {
            room_id: config.room_id,
            mode: config.mode,
            invite_code: config.invite_code,
            short_code: config.short_code,
            host_id: config.host_id,
            peers: vec![host],
            waiting_peers: Vec::new(),
            playing: false,
            anchor_pos: 0.0,
            anchor_unix_ms: config.now_ms,
            title_id: config.title_id.as_deref().and_then(clean_title_id),
            info_hash: config.info_hash.as_deref().and_then(clean_info_hash),
            duration: clean_duration(config.duration),
            anyone_can_control: config.anyone_can_control,
        };
        Self {
            state,
            resume_after_buffer: false,
            buffer_started_at_ms: None,
        }
    }

    pub fn state(&self) -> RoomState {
        self.state.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.state.peers.is_empty()
    }

    pub fn buffer_deadline_ms(&self) -> Option<i64> {
        self.resume_after_buffer
            .then_some(self.buffer_started_at_ms)
            .flatten()
            .map(|started| started + BUFFER_STALL_TIMEOUT_MS)
    }

    pub fn projected_pos(&self, now_ms: i64) -> f64 {
        if !self.state.playing {
            return self.state.anchor_pos;
        }
        let elapsed_secs = (now_ms - self.state.anchor_unix_ms).max(0) as f64 / 1000.0;
        clamp_pos(self.state.anchor_pos + elapsed_secs, self.state.duration)
    }

    pub fn join(&mut self, peer_id: String, name: &str, now_ms: i64) -> RoomState {
        let pos = self.projected_pos(now_ms);
        self.state.peers.push(Peer {
            id: peer_id,
            name: sanitize_name(name),
            waiting: false,
            pos,
        });
        self.state.clone()
    }

    pub fn leave(&mut self, peer_id: &str, now_ms: i64) -> bool {
        let before = self.state.peers.len();
        self.state.peers.retain(|peer| peer.id != peer_id);
        if self.state.peers.len() == before {
            return false;
        }
        if self.state.host_id == peer_id
            && let Some(next_host) = self.state.peers.first()
        {
            self.state.host_id = next_host.id.clone();
        }
        self.sync_waiting_peers();
        self.maybe_resume_after_buffer(now_ms);
        true
    }

    pub fn apply_intent(
        &mut self,
        peer_id: &str,
        action: IntentAction,
        pos: Option<f64>,
        now_ms: i64,
    ) -> Result<RoomState, &'static str> {
        if !self.can_control(peer_id) {
            return Err("Only the host can control playback.");
        }
        let current = self.projected_pos(now_ms);
        let next_pos = clamp_pos(pos.unwrap_or(current), self.state.duration);
        match action {
            IntentAction::Play => {
                self.state.playing = true;
                self.state.anchor_pos = next_pos;
                self.state.anchor_unix_ms = now_ms;
                self.clear_buffer_lockstep();
            }
            IntentAction::Pause => {
                self.state.playing = false;
                self.state.anchor_pos = next_pos;
                self.state.anchor_unix_ms = now_ms;
                self.resume_after_buffer = false;
                self.buffer_started_at_ms = None;
            }
            IntentAction::Seek => {
                self.state.anchor_pos = next_pos;
                self.state.anchor_unix_ms = now_ms;
            }
        }
        Ok(self.state.clone())
    }

    pub fn apply_buffer(
        &mut self,
        peer_id: &str,
        waiting: bool,
        pos: f64,
        now_ms: i64,
    ) -> Option<RoomState> {
        let clamped = clamp_pos(pos, self.state.duration);
        let peer = self.state.peers.iter_mut().find(|peer| peer.id == peer_id)?;
        let changed = peer.waiting != waiting || (peer.pos - clamped).abs() > 0.25;
        peer.waiting = waiting;
        peer.pos = clamped;
        if waiting && self.state.playing {
            self.state.anchor_pos = self.projected_pos(now_ms);
            self.state.anchor_unix_ms = now_ms;
            self.state.playing = false;
            self.resume_after_buffer = true;
            self.buffer_started_at_ms = Some(now_ms);
        }
        self.sync_waiting_peers();
        let resumed = self.maybe_resume_after_buffer(now_ms);
        (changed || resumed).then(|| self.state.clone())
    }

    pub fn expire_buffer_stall(&mut self, now_ms: i64) -> Option<RoomState> {
        let deadline = self.buffer_deadline_ms()?;
        if now_ms < deadline {
            return None;
        }
        self.state.playing = true;
        self.state.anchor_unix_ms = now_ms;
        self.clear_buffer_lockstep();
        Some(self.state.clone())
    }

    pub fn apply_media(
        &mut self,
        peer_id: &str,
        update: MediaUpdate,
        now_ms: i64,
    ) -> Result<RoomState, &'static str> {
        if self.state.host_id != peer_id {
            return Err("Only the host can change media.");
        }
        let title_id = clean_title_id(&update.title_id).ok_or("Invalid title ID.")?;
        let info_hash = match update.info_hash.as_deref() {
            Some(raw) => Some(clean_info_hash(raw).ok_or("Invalid info hash.")?),
            None => None,
        };
        self.state.title_id = Some(title_id);
        self.state.info_hash = info_hash;
        self.state.duration = clean_duration(update.duration);
        self.state.playing = false;
        self.state.anchor_pos = 0.0;
        self.state.anchor_unix_ms = now_ms;
        for peer in &mut self.state.peers {
            peer.pos = 0.0;
        }
        self.clear_buffer_lockstep();
        Ok(self.state.clone())
    }

    pub fn apply_settings(
        &mut self,
        peer_id: &str,
        anyone_can_control: bool,
    ) -> Result<RoomState, &'static str> {
        if self.state.host_id != peer_id {
            return Err("Only the host can change room settings.");
        }
        self.state.anyone_can_control = anyone_can_control;
        Ok(self.state.clone())
    }

    fn can_control(&self, peer_id: &str) -> bool {
        self.state.anyone_can_control || self.state.host_id == peer_id
    }

    fn sync_waiting_peers(&mut self) {
        self.state.waiting_peers = self
            .state
            .peers
            .iter()
            .filter(|peer| peer.waiting)
            .map(|peer| peer.id.clone())
            .collect();
    }

    fn maybe_resume_after_buffer(&mut self, now_ms: i64) -> bool {
        if !self.resume_after_buffer || !self.state.waiting_peers.is_empty() {
            return false;
        }
        self.state.playing = true;
        self.state.anchor_unix_ms = now_ms;
        self.resume_after_buffer = false;
        self.buffer_started_at_ms = None;
        true
    }

    fn clear_buffer_lockstep(&mut self) {
        for peer in &mut self.state.peers {
            peer.waiting = false;
        }
        self.state.waiting_peers.clear();
        self.resume_after_buffer = false;
        self.buffer_started_at_ms = None;
    }
}
