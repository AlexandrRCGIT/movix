use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimeListStatus {
    Watching,
    Planned,
    Completed,
    Dropped,
    OnHold,
}

impl AnimeListStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Watching => "watching",
            Self::Planned => "planned",
            Self::Completed => "completed",
            Self::Dropped => "dropped",
            Self::OnHold => "on_hold",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAnimeListItem {
    pub provider: String,
    pub anime_id: String,
    pub status: AnimeListStatus,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertAnimeListRequest {
    pub provider: String,
    pub anime_id: String,
    pub status: AnimeListStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchHistoryItem {
    pub provider: String,
    pub anime_id: String,
    pub episode_number: i32,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub is_watched: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateWatchProgressRequest {
    pub provider: String,
    pub anime_id: String,
    pub episode_number: i32,
    pub position_sec: f64,
    pub duration_sec: f64,
}
