use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomProvider {
    Kodik,
    Anilibria,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomTorrent {
    pub torrent_id: u64,
    pub file_index: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomMedia {
    pub title_id: String,
    pub provider: RoomProvider,
    pub material_id: String,
    pub translation_id: Option<String>,
    pub season: String,
    pub episode_id: String,
    pub torrent: Option<RoomTorrent>,
}

pub type CreateRoomRequest = RoomMedia;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomResponse {
    pub room_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchPartyMember {
    pub user_id: Uuid,
    pub username: String,
    pub is_host: bool,
    pub is_buffering: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchPartyState {
    pub room_code: String,
    pub event_id: u64,
    pub host_id: Uuid,
    pub host_deadline: Option<DateTime<Utc>>,
    pub media: RoomMedia,
    pub is_playing: bool,
    pub position_sec: f64,
    pub playback_rate: f64,
    pub updated_at: DateTime<Utc>,
    pub members: Vec<WatchPartyMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientWsFrame {
    pub seq: u64,
    #[serde(flatten)]
    pub command: ClientWsMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientWsMessage {
    Play {
        position_sec: f64,
    },
    Pause {
        position_sec: f64,
    },
    Seek {
        position_sec: f64,
    },
    SetRate {
        playback_rate: f64,
    },
    ChangeEpisode {
        media: RoomMedia,
    },
    Heartbeat {
        position_sec: f64,
        is_buffering: bool,
    },
    EndRoom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomCloseReason {
    HostEnded,
    HostTimeout,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerWsMessage {
    RoomState {
        state: WatchPartyState,
    },
    RoomClosed {
        event_id: u64,
        reason: RoomCloseReason,
    },
    Error {
        code: String,
        message: String,
    },
}
