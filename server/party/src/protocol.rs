use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "party/")]
pub enum RoomMode {
    #[default]
    P2p,
    Local,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "party/")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub waiting: bool,
    pub pos: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "party/")]
pub struct RoomState {
    pub room_id: String,
    pub mode: RoomMode,
    pub invite_code: String,
    pub short_code: String,
    pub host_id: String,
    pub peers: Vec<Peer>,
    pub waiting_peers: Vec<String>,
    pub playing: bool,
    pub anchor_pos: f64,
    pub anchor_unix_ms: i64,
    pub title_id: Option<String>,
    pub info_hash: Option<String>,
    pub duration: Option<f64>,
    pub anyone_can_control: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "party/")]
pub enum IntentAction {
    Play,
    Pause,
    Seek,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "party/")]
pub enum ClientMessage {
    Create {
        #[serde(default)]
        mode: RoomMode,
        name: String,
        #[serde(default)]
        title_id: Option<String>,
        #[serde(default)]
        info_hash: Option<String>,
        #[serde(default)]
        duration: Option<f64>,
        #[serde(default)]
        anyone_can_control: bool,
    },
    Join {
        code: String,
        name: String,
    },
    Leave,
    Intent {
        action: IntentAction,
        #[serde(default)]
        pos: Option<f64>,
    },
    Buffer {
        waiting: bool,
        pos: f64,
    },
    Media {
        title_id: String,
        #[serde(default)]
        info_hash: Option<String>,
        #[serde(default)]
        duration: Option<f64>,
    },
    Settings {
        anyone_can_control: bool,
    },
    Ping {
        client_unix_ms: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export_to = "party/")]
pub enum ServerMessage {
    Joined {
        peer_id: String,
        state: RoomState,
    },
    State {
        state: RoomState,
    },
    Pong {
        client_unix_ms: i64,
        server_unix_ms: i64,
    },
    Left {
        reason: Option<String>,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export_to = "party/")]
pub struct PartyToken {
    pub token: String,
    pub ws_url: String,
}
