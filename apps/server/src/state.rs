use std::{collections::HashMap, sync::Arc, time::Duration};

use chrono::Utc;
use dashmap::DashMap;
use movex_shared::{
    ClientWsMessage, RoomCloseReason, RoomMedia, RoomProvider, ServerWsMessage, WatchPartyMember,
    WatchPartyState,
};
use sqlx::PgPool;
use tokio::{
    sync::{broadcast, Mutex, Notify},
    time::Instant,
};
use uuid::Uuid;

use crate::config::Config;

pub const HOST_GRACE: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Config,
    pub rooms: Arc<DashMap<String, Arc<RoomHandle>>>,
}

pub struct RoomHandle {
    pub room: Mutex<Room>,
    pub tx: broadcast::Sender<Arc<ServerWsMessage>>,
    pub deadline_changed: Notify,
}

pub struct Room {
    state: WatchPartyState,
    anchored_at: Instant,
    pub deadline: Option<Instant>,
    pub closed: Option<RoomCloseReason>,
    connections: HashMap<Uuid, Uuid>,
}

pub fn validate_media(media: &RoomMedia) -> Result<(), &'static str> {
    fn label(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 128
            && value.chars().any(|c| c.is_alphanumeric())
            && value
                .chars()
                .all(|c| c.is_alphanumeric() || " ._-".contains(c))
            && value.trim() == value
    }
    let valid_title = media.title_id.strip_prefix("mx:").is_some_and(|id| {
        !id.starts_with('0')
            && id.len() <= 20
            && id.bytes().all(|b| b.is_ascii_digit())
            && id.parse::<u64>().is_ok_and(|n| n > 0)
    });
    let valid_episode = match media.episode_id.split_once('/') {
        Some((season, episode)) => {
            media.provider == RoomProvider::Kodik && season == media.season && label(episode)
        }
        None => label(&media.episode_id),
    };
    if !valid_title
        || !label(&media.material_id)
        || !label(&media.season)
        || !valid_episode
        || media.translation_id.as_deref().is_some_and(|id| !label(id))
        || media
            .torrent
            .as_ref()
            .is_some_and(|t| t.torrent_id == 0 || media.provider != RoomProvider::Anilibria)
    {
        return Err("Invalid catalog media identifiers");
    }
    Ok(())
}

impl RoomHandle {
    pub fn new(code: String, host_id: Uuid, media: RoomMedia) -> Self {
        let now = Instant::now();
        let mut room = Room {
            state: WatchPartyState {
                room_code: code,
                event_id: 0,
                host_id,
                host_deadline: None,
                media,
                is_playing: false,
                position_sec: 0.0,
                playback_rate: 1.0,
                updated_at: Utc::now(),
                members: Vec::new(),
            },
            anchored_at: now,
            deadline: None,
            closed: None,
            connections: HashMap::new(),
        };
        room.start_grace(now);
        Self {
            room: Mutex::new(room),
            tx: broadcast::channel(64).0,
            deadline_changed: Notify::new(),
        }
    }

    // Publish under the room lock so concurrent senders preserve event order.
    pub fn publish(&self, room: &mut Room, now: Instant) {
        room.advance(now);
        room.state.event_id += 1;
        let _ = self.tx.send(Arc::new(room.message()));
    }
}

impl Room {
    pub fn has_connection(&self, user: Uuid, connection: Uuid) -> bool {
        self.connections.get(&user) == Some(&connection)
    }

    pub fn snapshot(&mut self, now: Instant) -> WatchPartyState {
        self.advance(now);
        self.state.clone()
    }

    pub fn message(&self) -> ServerWsMessage {
        match self.closed {
            Some(reason) => ServerWsMessage::RoomClosed {
                event_id: self.state.event_id,
                reason,
            },
            None => ServerWsMessage::RoomState {
                state: self.state.clone(),
            },
        }
    }

    fn advance(&mut self, now: Instant) {
        let host_buffering = self
            .state
            .members
            .iter()
            .any(|m| m.is_host && m.is_buffering);
        if self.state.is_playing && !host_buffering {
            self.state.position_sec +=
                now.duration_since(self.anchored_at).as_secs_f64() * self.state.playback_rate;
        }
        self.anchored_at = now;
        self.state.updated_at = Utc::now();
    }

    fn start_grace(&mut self, now: Instant) {
        self.deadline = Some(now + HOST_GRACE);
        self.state.host_deadline =
            Some(Utc::now() + chrono::TimeDelta::seconds(HOST_GRACE.as_secs() as i64));
    }

    pub fn expired(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|deadline| now >= deadline)
    }

    pub fn join(&mut self, user: Uuid, username: String, connection: Uuid, now: Instant) {
        self.advance(now);
        let is_host = self.state.host_id == user;
        if is_host {
            self.deadline = None;
            self.state.host_deadline = None;
        }
        self.connections.insert(user, connection);
        self.state.members.retain(|m| m.user_id != user);
        self.state.members.push(WatchPartyMember {
            user_id: user,
            username,
            is_host,
            is_buffering: false,
        });
    }

    pub fn disconnect(&mut self, user: Uuid, connection: Uuid, now: Instant) -> bool {
        if self.closed.is_some() || !self.has_connection(user, connection) {
            return false;
        }
        self.advance(now);
        self.connections.remove(&user);
        self.state.members.retain(|m| m.user_id != user);
        if self.state.host_id == user {
            self.state.is_playing = false;
            self.start_grace(now);
        }
        true
    }

    // The transport verifies the connection generation before dispatching.
    pub fn command(
        &mut self,
        user: Uuid,
        command: ClientWsMessage,
        now: Instant,
    ) -> Result<bool, (&'static str, &'static str)> {
        use ClientWsMessage::*;
        let is_host = self.state.host_id == user;
        if !is_host && !matches!(command, Heartbeat { .. }) {
            return Err(("forbidden", "Only the host can control playback"));
        }
        match &command {
            Play { position_sec }
            | Pause { position_sec }
            | Seek { position_sec }
            | Heartbeat { position_sec, .. }
                if !position_sec.is_finite() || !(0.0..=u32::MAX as f64).contains(position_sec) =>
            {
                return Err((
                    "invalid_position",
                    "Position must be a nonnegative playback time",
                ));
            }
            SetRate { playback_rate } if !(0.25..=4.0).contains(playback_rate) => {
                return Err(("invalid_rate", "Playback rate must be between 0.25 and 4"));
            }
            ChangeEpisode { media } => {
                validate_media(media).map_err(|detail| ("invalid_media", detail))?
            }
            _ => {}
        }
        self.advance(now);
        match command {
            Play { position_sec } => {
                self.state.is_playing = true;
                self.state.position_sec = position_sec;
            }
            Pause { position_sec } => {
                self.state.is_playing = false;
                self.state.position_sec = position_sec;
            }
            Seek { position_sec } => self.state.position_sec = position_sec,
            SetRate { playback_rate } => self.state.playback_rate = playback_rate,
            ChangeEpisode { media } => {
                self.state.media = media;
                self.state.is_playing = false;
                self.state.position_sec = 0.0;
                for member in &mut self.state.members {
                    member.is_buffering = false;
                }
            }
            EndRoom => self.closed = Some(RoomCloseReason::HostEnded),
            Heartbeat {
                position_sec,
                is_buffering,
            } => {
                let member = self
                    .state
                    .members
                    .iter_mut()
                    .find(|m| m.user_id == user)
                    .expect("current room connection");
                let changed = member.is_buffering != is_buffering;
                member.is_buffering = is_buffering;
                if is_host {
                    self.state.position_sec = position_sec;
                }
                return Ok(is_host || changed);
            }
        }
        Ok(true)
    }
}
