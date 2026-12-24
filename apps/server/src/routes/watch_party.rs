use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    response::Response,
    Json,
};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use movex_shared::{
    ClientWsMessage, CreateRoomRequest, CreateRoomResponse, ServerWsMessage, WatchPartyMember,
    WatchPartyState,
};
use rand::Rng;
use serde::Deserialize;
use std::sync::Arc;

use crate::{
    auth::{decode_access_token, AuthUser},
    error::AppError,
    state::{AppState, RoomHandle},
};

fn generate_room_code() -> String {
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..6)
        .map(|_| CHARSET[rng.gen_range(0..CHARSET.len())] as char)
        .collect()
}

pub async fn create_room(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateRoomRequest>,
) -> Result<Json<CreateRoomResponse>, AppError> {
    let mut room_code = generate_room_code();
    while state.rooms.contains_key(&room_code) {
        room_code = generate_room_code();
    }

    let handle = Arc::new(RoomHandle::new(
        room_code.clone(),
        auth.user_id,
        req.provider,
        req.title_id,
        req.episode_number,
    ));
    state.rooms.insert(room_code.clone(), handle);

    Ok(Json(CreateRoomResponse { room_code }))
}

pub async fn get_room(
    State(state): State<AppState>,
    _auth: AuthUser,
    Path(code): Path<String>,
) -> Result<Json<WatchPartyState>, AppError> {
    let handle = state
        .rooms
        .get(&code.to_uppercase())
        .ok_or_else(|| AppError::NotFound("Room not found".into()))?;
    let snapshot = handle.state.read().await.clone();
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
pub struct WsAuthQuery {
    pub token: String,
}

pub async fn ws_room(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(code): Path<String>,
    Query(query): Query<WsAuthQuery>,
) -> Result<Response, AppError> {
    let auth = decode_access_token(&query.token, &state.config.jwt_secret)?;
    let room_code = code.to_uppercase();
    let handle = state
        .rooms
        .get(&room_code)
        .map(|r| r.value().clone())
        .ok_or_else(|| AppError::NotFound("Room not found".into()))?;

    Ok(ws.on_upgrade(move |socket| handle_ws(socket, state, room_code, handle, auth)))
}

async fn handle_ws(
    socket: WebSocket,
    app_state: AppState,
    room_code: String,
    room: Arc<RoomHandle>,
    auth: AuthUser,
) {
    let (mut sender, mut receiver) = socket.split();

    let is_host = {
        let guard = room.state.read().await;
        guard.host_id == auth.user_id
    };

    let member = WatchPartyMember {
        user_id: auth.user_id,
        username: auth.username.clone(),
        is_host,
        is_buffering: false,
    };
    room.upsert_member(member.clone()).await;

    let snapshot = room.state.read().await.clone();
    if let Ok(json) = serde_json::to_string(&ServerWsMessage::RoomState { state: snapshot }) {
        let _ = sender.send(Message::Text(json.into())).await;
    }

    let _ = room.tx.send(ServerWsMessage::MemberJoined { member });

    let mut rx = room.tx.subscribe();
    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(text) = msg {
            let Ok(client_msg) = serde_json::from_str::<ClientWsMessage>(&text) else {
                continue;
            };

            match client_msg {
                ClientWsMessage::Play { position_sec }
                | ClientWsMessage::Pause { position_sec }
                | ClientWsMessage::Seek { position_sec }
                | ClientWsMessage::ChangeEpisode { .. } => {
                    if !is_host {
                        let _ = room.tx.send(ServerWsMessage::Error {
                            message: "Only host can control playback".into(),
                        });
                        continue;
                    }

                    let sync_msg = {
                        let mut guard = room.state.write().await;
                        match client_msg {
                            ClientWsMessage::Play { position_sec } => {
                                guard.is_playing = true;
                                guard.position_sec = position_sec;
                            }
                            ClientWsMessage::Pause { position_sec } => {
                                guard.is_playing = false;
                                guard.position_sec = position_sec;
                            }
                            ClientWsMessage::Seek { position_sec } => {
                                guard.position_sec = position_sec;
                            }
                            ClientWsMessage::ChangeEpisode {
                                provider,
                                title_id,
                                episode_number,
                            } => {
                                guard.provider = provider;
                                guard.title_id = title_id;
                                guard.episode_number = episode_number;
                                guard.position_sec = 0.0;
                                guard.is_playing = false;
                            }
                            ClientWsMessage::Heartbeat { .. } => {}
                        }
                        guard.updated_at = Utc::now();

                        ServerWsMessage::Sync {
                            is_playing: guard.is_playing,
                            position_sec: guard.position_sec,
                            episode_number: guard.episode_number,
                            provider: guard.provider.clone(),
                            title_id: guard.title_id.clone(),
                            updated_at: guard.updated_at,
                        }
                    };

                    let _ = room.tx.send(sync_msg);
                }
                ClientWsMessage::Heartbeat {
                    position_sec,
                    is_buffering,
                } => {
                    let mut guard = room.state.write().await;
                    if is_host {
                        guard.position_sec = position_sec;
                        guard.updated_at = Utc::now();
                    }
                    if let Some(m) = guard.members.iter_mut().find(|m| m.user_id == auth.user_id) {
                        m.is_buffering = is_buffering;
                    }
                }
            }
        }
    }

    send_task.abort();
    let remaining = room.remove_member(auth.user_id).await;
    let _ = room.tx.send(ServerWsMessage::MemberLeft {
        user_id: auth.user_id,
    });

    if remaining == 0 {
        app_state.rooms.remove(&room_code);
    }
}
