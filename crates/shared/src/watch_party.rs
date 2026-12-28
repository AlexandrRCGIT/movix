use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
    pub host_id: Uuid,
    pub provider: String,
    pub title_id: String,
    pub episode_number: u32,
    pub is_playing: bool,
    pub position_sec: f64,
    pub updated_at: DateTime<Utc>,
    pub members: Vec<WatchPartyMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomRequest {
    pub provider: String,
    pub title_id: String,
    pub episode_number: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomResponse {
    pub room_code: String,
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
    ChangeEpisode {
        provider: String,
        title_id: String,
        episode_number: u32,
    },
    Heartbeat {
        position_sec: f64,
        is_buffering: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerWsMessage {
    RoomState {
        state: WatchPartyState,
    },
    Sync {
        is_playing: bool,
        position_sec: f64,
        episode_number: u32,
        provider: String,
        title_id: String,
        updated_at: DateTime<Utc>,
    },
    MemberJoined {
        member: WatchPartyMember,
    },
    MemberLeft {
        user_id: Uuid,
    },
    Error {
        message: String,
    },
}
