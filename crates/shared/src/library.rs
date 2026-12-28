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

/// A missing key represents an unset field. An empty object is a tombstone.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryRecord {
    pub title_id: String,
    pub revision: i64,
    pub fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LibraryChanges {
    pub records: Vec<LibraryRecord>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryOperation {
    pub operation_id: uuid::Uuid,
    pub title_id: String,
    pub base_revision: i64,
    pub patch: serde_json::Map<String, serde_json::Value>,
}

pub fn validate_library_patch(patch: &serde_json::Map<String, serde_json::Value>) -> bool {
    !patch.is_empty()
        && patch.iter().all(|(field, v)| match field.as_str() {
            "status" => v.is_null() || serde_json::from_value::<AnimeListStatus>(v.clone()).is_ok(),
            "favorite" | "watched" => v.is_null() || v.is_boolean(),
            "progress" | "summary" | "legacy" => v.is_null() || v.is_object(),
            "history" => v.is_null() || v.is_array(),
            field if episode_field(field) => v.is_null() || v.is_object(),
            _ => false,
        })
}

fn episode_field(field: &str) -> bool {
    let mut parts = field.split(':');
    parts.next() == Some("episode")
        && (0..2).all(|_| parts.next().is_some_and(|n| n.parse::<u32>().is_ok()))
        && parts.next().is_none()
}

impl LibraryOperation {
    pub fn new(
        title_id: String,
        base_revision: i64,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> Self {
        Self {
            operation_id: uuid::Uuid::new_v4(),
            title_id,
            base_revision,
            patch,
        }
    }
}
