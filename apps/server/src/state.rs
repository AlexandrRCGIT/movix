use dashmap::DashMap;
use movex_shared::{ServerWsMessage, WatchPartyMember, WatchPartyState};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::config::Config;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Config,
    pub rooms: Arc<DashMap<String, Arc<RoomHandle>>>,
}

pub struct RoomHandle {
    pub state: tokio::sync::RwLock<WatchPartyState>,
    pub tx: broadcast::Sender<ServerWsMessage>,
}

impl RoomHandle {
    pub fn new(
        room_code: String,
        host_id: Uuid,
        provider: String,
        title_id: String,
        episode_number: u32,
    ) -> Self {
        let (tx, _) = broadcast::channel(64);
        let state = WatchPartyState {
            room_code,
            host_id,
            provider,
            title_id,
            episode_number,
            is_playing: false,
            position_sec: 0.0,
            updated_at: chrono::Utc::now(),
            members: Vec::new(),
        };
        Self {
            state: tokio::sync::RwLock::new(state),
            tx,
        }
    }

    pub async fn upsert_member(&self, member: WatchPartyMember) {
        let mut guard = self.state.write().await;
        if let Some(existing) = guard
            .members
            .iter_mut()
            .find(|m| m.user_id == member.user_id)
        {
            *existing = member;
        } else {
            guard.members.push(member);
        }
    }

    pub async fn remove_member(&self, user_id: Uuid) -> usize {
        let mut guard = self.state.write().await;
        guard.members.retain(|m| m.user_id != user_id);
        guard.members.len()
    }
}
