use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::EndpointAddr;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::code::{Invite, generate_secret, generate_short_code, normalize_short_code};
use crate::protocol::{ClientMessage, RoomMode, RoomState, ServerMessage};
use crate::room::{CreateRoom, MediaUpdate, Room, now_unix_ms};

const BROADCAST_CAPACITY: usize = 64;

pub struct CreateConfig {
    pub mode: RoomMode,
    pub host_name: String,
    pub title_id: Option<String>,
    pub info_hash: Option<String>,
    pub duration: Option<f64>,
    pub anyone_can_control: bool,
    pub endpoint_addr: Option<EndpointAddr>,
}

pub struct JoinedRoom {
    pub short_code: String,
    pub peer_id: String,
    pub state: RoomState,
    pub updates: broadcast::Receiver<RoomState>,
}

struct StallTimer {
    deadline_ms: i64,
    handle: tokio::task::JoinHandle<()>,
}

struct RoomEntry {
    secret: String,
    room: Mutex<Room>,
    tx: broadcast::Sender<RoomState>,
    stall_timer: Mutex<Option<StallTimer>>,
}

impl Drop for RoomEntry {
    fn drop(&mut self) {
        if let Ok(mut timer) = self.stall_timer.lock()
            && let Some(existing) = timer.take()
        {
            existing.handle.abort();
        }
    }
}

#[derive(Clone, Default)]
pub struct Hub {
    rooms: Arc<Mutex<HashMap<String, Arc<RoomEntry>>>>,
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(&self, config: CreateConfig) -> JoinedRoom {
        let mut rooms = self.rooms.lock().unwrap();
        let short_code = unique_short_code(&rooms);
        let secret = generate_secret();
        let invite_code = match &config.endpoint_addr {
            Some(addr) => Invite::from_addr(short_code.clone(), secret.clone(), addr).encode(),
            None => short_code.clone(),
        };
        let room_id = Uuid::new_v4().to_string();
        let host_id = Uuid::new_v4().to_string();
        let room = Room::new(CreateRoom {
            room_id,
            mode: config.mode,
            invite_code,
            short_code: short_code.clone(),
            host_id: host_id.clone(),
            host_name: config.host_name,
            title_id: config.title_id,
            info_hash: config.info_hash,
            duration: config.duration,
            anyone_can_control: config.anyone_can_control,
            now_ms: now_unix_ms(),
        });
        let state = room.state();
        let (tx, updates) = broadcast::channel(BROADCAST_CAPACITY);
        let entry = Arc::new(RoomEntry {
            secret,
            room: Mutex::new(room),
            tx,
            stall_timer: Mutex::new(None),
        });
        rooms.insert(short_code.clone(), entry);
        JoinedRoom {
            short_code,
            peer_id: host_id,
            state,
            updates,
        }
    }

    pub fn join_local(&self, code: &str, name: &str) -> Result<JoinedRoom, &'static str> {
        let short_code = normalize_short_code(code).ok_or("Invalid room code.")?;
        let entry = self.entry(&short_code).ok_or("Room not found.")?;
        Ok(join_entry(short_code, &entry, name))
    }

    pub fn join_p2p(
        &self,
        code: &str,
        secret: &str,
        name: &str,
    ) -> Result<JoinedRoom, &'static str> {
        let short_code = normalize_short_code(code).ok_or("Invalid room code.")?;
        let entry = self.entry(&short_code).ok_or("Room not found.")?;
        if entry.secret != secret {
            return Err("Invalid room invite.");
        }
        Ok(join_entry(short_code, &entry, name))
    }

    pub fn leave(&self, short_code: &str, peer_id: &str) {
        let Some(entry) = self.entry(short_code) else {
            return;
        };
        let (empty, deadline) = {
            let mut room = entry.room.lock().unwrap();
            if !room.leave(peer_id, now_unix_ms()) {
                return;
            }
            let empty = room.is_empty();
            if !empty {
                let _ = entry.tx.send(room.state());
            }
            (empty, if empty { None } else { room.buffer_deadline_ms() })
        };
        sync_stall_timer(&entry, deadline);
        if empty {
            let mut rooms = self.rooms.lock().unwrap();
            if let Some(current) = rooms.get(short_code)
                && Arc::ptr_eq(current, &entry)
                && current.room.lock().unwrap().is_empty()
            {
                rooms.remove(short_code);
            }
        }
    }

    pub fn handle_message(
        &self,
        short_code: &str,
        peer_id: &str,
        message: ClientMessage,
    ) -> Option<ServerMessage> {
        match message {
            ClientMessage::Ping { client_unix_ms } => Some(ServerMessage::Pong {
                client_unix_ms,
                server_unix_ms: now_unix_ms(),
            }),
            ClientMessage::Intent { action, pos } => {
                let entry = self.entry(short_code)?;
                let (result, deadline) = {
                    let mut room = entry.room.lock().unwrap();
                    let result = room.apply_intent(peer_id, action, pos, now_unix_ms());
                    (result, room.buffer_deadline_ms())
                };
                sync_stall_timer(&entry, deadline);
                broadcast_or_error(&entry, result)
            }
            ClientMessage::Buffer { waiting, pos } => {
                let entry = self.entry(short_code)?;
                let deadline = {
                    let mut room = entry.room.lock().unwrap();
                    if let Some(state) = room.apply_buffer(peer_id, waiting, pos, now_unix_ms()) {
                        let _ = entry.tx.send(state);
                    }
                    room.buffer_deadline_ms()
                };
                sync_stall_timer(&entry, deadline);
                None
            }
            ClientMessage::Media {
                title_id,
                info_hash,
                duration,
            } => {
                let entry = self.entry(short_code)?;
                let (result, deadline) = {
                    let mut room = entry.room.lock().unwrap();
                    let result = room.apply_media(
                        peer_id,
                        MediaUpdate {
                            title_id,
                            info_hash,
                            duration,
                        },
                        now_unix_ms(),
                    );
                    (result, room.buffer_deadline_ms())
                };
                sync_stall_timer(&entry, deadline);
                broadcast_or_error(&entry, result)
            }
            ClientMessage::Settings { anyone_can_control } => {
                let entry = self.entry(short_code)?;
                let mut room = entry.room.lock().unwrap();
                let result = room.apply_settings(peer_id, anyone_can_control);
                broadcast_or_error(&entry, result)
            }
            ClientMessage::Create { .. } | ClientMessage::Join { .. } | ClientMessage::Leave => {
                None
            }
        }
    }

    pub fn room_count(&self) -> usize {
        self.rooms.lock().unwrap().len()
    }

    pub fn state(&self, short_code: &str) -> Option<RoomState> {
        let entry = self.entry(short_code)?;
        let room = entry.room.lock().unwrap();
        Some(room.state())
    }

    fn entry(&self, short_code: &str) -> Option<Arc<RoomEntry>> {
        self.rooms.lock().unwrap().get(short_code).cloned()
    }
}

fn unique_short_code(rooms: &HashMap<String, Arc<RoomEntry>>) -> String {
    loop {
        let code = generate_short_code();
        if !rooms.contains_key(&code) {
            return code;
        }
    }
}

fn join_entry(short_code: String, entry: &Arc<RoomEntry>, name: &str) -> JoinedRoom {
    let peer_id = Uuid::new_v4().to_string();
    let mut room = entry.room.lock().unwrap();
    let state = room.join(peer_id.clone(), name, now_unix_ms());
    let _ = entry.tx.send(state.clone());
    let updates = entry.tx.subscribe();
    JoinedRoom {
        short_code,
        peer_id,
        state,
        updates,
    }
}

fn broadcast_or_error(
    entry: &RoomEntry,
    result: Result<RoomState, &'static str>,
) -> Option<ServerMessage> {
    match result {
        Ok(state) => {
            let _ = entry.tx.send(state);
            None
        }
        Err(message) => Some(ServerMessage::Error {
            message: message.to_owned(),
        }),
    }
}

fn sync_stall_timer(entry: &Arc<RoomEntry>, deadline: Option<i64>) {
    let mut slot = entry.stall_timer.lock().unwrap();
    let Some(deadline_ms) = deadline else {
        if let Some(existing) = slot.take() {
            existing.handle.abort();
        }
        return;
    };
    if let Some(existing) = slot.as_ref()
        && existing.deadline_ms == deadline_ms
        && !existing.handle.is_finished()
    {
        return;
    }
    if let Some(existing) = slot.take() {
        existing.handle.abort();
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let wait_ms = (deadline_ms - now_unix_ms()).max(0) as u64;
    let target = Arc::clone(entry);
    let handle = runtime.spawn(async move {
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        let mut room = target.room.lock().unwrap();
        if let Some(state) = room.expire_buffer_stall(now_unix_ms()) {
            let _ = target.tx.send(state);
        }
    });
    *slot = Some(StallTimer { deadline_ms, handle });
}
