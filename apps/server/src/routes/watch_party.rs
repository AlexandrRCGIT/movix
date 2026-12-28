use std::{sync::Arc, time::Duration};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, RawQuery, State,
    },
    response::Response,
    Json,
};
use dashmap::mapref::entry::Entry;
use movex_shared::{
    ClientWsFrame, CreateRoomRequest, CreateRoomResponse, RoomCloseReason, ServerWsMessage,
    WatchPartyState,
};
use rand::Rng;
use tokio::{
    sync::broadcast,
    time::{sleep_until, timeout, Instant},
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::AppError,
    state::{validate_media, AppState, RoomHandle},
};

const ROOM_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const SYNC_PERIOD: Duration = Duration::from_secs(5);
const CLIENT_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

fn generate_room_code() -> String {
    let mut rng = rand::thread_rng();
    (0..6)
        .map(|_| ROOM_ALPHABET[rng.gen_range(0..ROOM_ALPHABET.len())] as char)
        .collect()
}

fn room_missing() -> AppError {
    AppError::NotFound("Room ended or code is unknown".into())
}

fn find_room(state: &AppState, code: &str) -> Result<Arc<RoomHandle>, AppError> {
    let code = code.to_ascii_uppercase();
    if code.len() != 6 || !code.bytes().all(|c| ROOM_ALPHABET.contains(&c)) {
        return Err(room_missing());
    }
    state
        .rooms
        .get(&code)
        .map(|entry| entry.value().clone())
        .ok_or_else(room_missing)
}

pub async fn create_room(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(media): Json<CreateRoomRequest>,
) -> Result<Json<CreateRoomResponse>, AppError> {
    validate_media(&media).map_err(|detail| AppError::BadRequest(detail.into()))?;
    loop {
        let room_code = generate_room_code();
        if let Entry::Vacant(slot) = state.rooms.entry(room_code.clone()) {
            let room = Arc::new(RoomHandle::new(room_code.clone(), auth.user_id, media));
            slot.insert(room.clone());
            tokio::spawn(run_room(state.clone(), room_code.clone(), room));
            return Ok(Json(CreateRoomResponse { room_code }));
        }
    }
}

async fn run_room(state: AppState, code: String, handle: Arc<RoomHandle>) {
    let mut next_sync = Instant::now() + SYNC_PERIOD;
    loop {
        let wake_at = {
            let mut room = handle.room.lock().await;
            let now = Instant::now();
            if room.closed.is_none() && room.expired(now) {
                room.closed = Some(RoomCloseReason::HostTimeout);
                handle.publish(&mut room, now);
            }
            if room.closed.is_some() {
                break;
            }
            if now >= next_sync {
                handle.publish(&mut room, now);
                next_sync = now + SYNC_PERIOD;
            }
            room.deadline
                .map_or(next_sync, |deadline| deadline.min(next_sync))
        };
        tokio::select! {
            _ = sleep_until(wake_at) => {}
            _ = handle.deadline_changed.notified() => {}
        }
    }
    state
        .rooms
        .remove_if(&code, |_, entry| Arc::ptr_eq(entry, &handle));
}

pub async fn get_room(
    State(state): State<AppState>,
    _auth: AuthUser,
    Path(code): Path<String>,
) -> Result<Json<WatchPartyState>, AppError> {
    let handle = find_room(&state, &code)?;
    let mut room = handle.room.lock().await;
    let now = Instant::now();
    if room.closed.is_some() || room.expired(now) {
        return Err(room_missing());
    }
    Ok(Json(room.snapshot(now)))
}

pub async fn ws_room(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    auth: AuthUser,
    Path(code): Path<String>,
    RawQuery(query): RawQuery,
) -> Result<Response, AppError> {
    if query.is_some() {
        return Err(AppError::BadRequest(
            "Room WebSockets do not accept query parameters".into(),
        ));
    }
    let handle = find_room(&state, &code)?;
    {
        let room = handle.room.lock().await;
        if room.closed.is_some() || room.expired(Instant::now()) {
            return Err(room_missing());
        }
    }
    Ok(ws
        .max_message_size(16 * 1024)
        .max_frame_size(16 * 1024)
        .on_upgrade(move |socket| handle_ws(socket, handle, state, auth)))
}

async fn send(socket: &mut WebSocket, msg: &ServerWsMessage) -> bool {
    let Ok(text) = serde_json::to_string(msg) else {
        return false;
    };
    matches!(
        timeout(WRITE_TIMEOUT, socket.send(Message::Text(text.into()))).await,
        Ok(Ok(()))
    )
}

fn error(code: &str, message: &str) -> ServerWsMessage {
    ServerWsMessage::Error {
        code: code.into(),
        message: message.into(),
    }
}

async fn apply(
    handle: &RoomHandle,
    user: Uuid,
    connection: Uuid,
    frame: ClientWsFrame,
) -> Result<(), ServerWsMessage> {
    let mut room = handle.room.lock().await;
    let now = Instant::now();
    if !room.has_connection(user, connection) {
        return Err(error(
            "replaced",
            "Another connection joined with this account",
        ));
    }
    if room.closed.is_some() || room.expired(now) {
        // A terminal event is pending delivery.
        return Ok(());
    }
    let changed = room
        .command(user, frame.command, now)
        .map_err(|(code, detail)| error(code, detail))?;
    if changed {
        handle.publish(&mut room, now);
    }
    if room.closed.is_some() {
        handle.deadline_changed.notify_one();
    }
    Ok(())
}

async fn handle_ws(
    mut socket: WebSocket,
    handle: Arc<RoomHandle>,
    state: AppState,
    auth: AuthUser,
) {
    let AuthUser {
        user_id: user,
        username,
        session_id,
    } = auth;
    let connection = Uuid::new_v4();
    let mut room = handle.room.lock().await;
    let now = Instant::now();
    if room.closed.is_some() || room.expired(now) {
        if room.closed.is_none() {
            room.closed = Some(RoomCloseReason::HostTimeout);
            handle.publish(&mut room, now);
            handle.deadline_changed.notify_one();
        }
        let terminal = room.message();
        drop(room);
        send(&mut socket, &terminal).await;
        return;
    }
    let mut events = handle.tx.subscribe();
    room.join(user, username, connection, now);
    handle.publish(&mut room, now);
    drop(room);
    handle.deadline_changed.notify_one();

    let mut last_seq = 0;
    let mut last_event = None;
    let mut check_session = Instant::now() + SYNC_PERIOD;
    let mut idle_deadline = Instant::now() + CLIENT_TIMEOUT;
    loop {
        tokio::select! {
            _ = sleep_until(idle_deadline) => break,
            _ = sleep_until(check_session) => {
                if !matches!(timeout(WRITE_TIMEOUT, crate::auth::require_session(&state, user, session_id)).await, Ok(Ok(()))) {
                    send(&mut socket, &error("unauthorized", "Session unavailable")).await;
                    break;
                }
                check_session = Instant::now() + SYNC_PERIOD;
            }
            delivery = events.recv() => {
                let room = handle.room.lock().await;
                if !room.has_connection(user, connection) {
                    drop(room);
                    send(&mut socket, &error("replaced", "Another connection joined with this account")).await;
                    break;
                }
                let event = match delivery {
                    Ok(event) => event,
                    Err(broadcast::error::RecvError::Lagged(_)) => Arc::new(room.message()),
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                drop(room);
                let id = match &*event {
                    ServerWsMessage::RoomState { state } => state.event_id,
                    ServerWsMessage::RoomClosed { event_id, .. } => *event_id,
                    ServerWsMessage::Error { .. } => unreachable!("room broadcasts only numbered events"),
                };
                if last_event.is_some_and(|last| id <= last) { continue; }
                if !send(&mut socket, &event).await || matches!(&*event, ServerWsMessage::RoomClosed { .. }) { break; }
                last_event = Some(id);
            }
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                idle_deadline = Instant::now() + CLIENT_TIMEOUT;
                let reply = match msg {
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => continue,
                    Message::Binary(_) => Some(error("invalid_frame", "Expected a JSON text message")),
                    Message::Text(text) => match serde_json::from_str::<ClientWsFrame>(&text) {
                        Ok(frame) if frame.seq > last_seq => {
                            last_seq = frame.seq;
                            apply(&handle, user, connection, frame).await.err()
                        }
                        Ok(_) => Some(error("stale_command", "Command sequence already processed")),
                        Err(_) => Some(error("invalid_frame", "Invalid room command or sequence")),
                    }
                };
                if let Some(msg) = reply {
                    if !send(&mut socket, &msg).await { break; }
                }
            }
        }
    }
    {
        let mut room = handle.room.lock().await;
        let now = Instant::now();
        if room.disconnect(user, connection, now) {
            handle.publish(&mut room, now);
            handle.deadline_changed.notify_one();
        }
    }
    let _ = timeout(WRITE_TIMEOUT, socket.send(Message::Close(None))).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        routing::{get, post},
        Router,
    };
    use dashmap::DashMap;
    use futures_util::{SinkExt, StreamExt};
    use movex_shared::{ClientWsMessage, RoomMedia, RoomProvider};
    use serde_json::{json, Value};
    use sqlx::postgres::PgPoolOptions;
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{client::IntoClientRequest, Message as ClientMessage},
        MaybeTlsStream, WebSocketStream,
    };

    use crate::{auth, config::Config, state::HOST_GRACE};

    fn media() -> RoomMedia {
        RoomMedia {
            title_id: "mx:123".into(),
            provider: RoomProvider::Kodik,
            material_id: "serial-11".into(),
            season: "1".into(),
            episode_id: "1/SP".into(),
            translation_id: Some("45".into()),
            torrent: None,
        }
    }

    #[tokio::test]
    async fn clock_roles_buffering_and_replacement() {
        let host = Uuid::new_v4();
        let guest = Uuid::new_v4();
        let old = Uuid::new_v4();
        let current = Uuid::new_v4();
        let handle = RoomHandle::new("ABCD23".into(), host, media());
        let mut room = handle.room.lock().await;
        let t = Instant::now();
        room.join(host, "host".into(), old, t);
        room.join(host, "host".into(), current, t);
        assert!(!room.disconnect(host, old, t));
        room.join(guest, "guest".into(), Uuid::new_v4(), t);
        assert_eq!(room.snapshot(t).members.len(), 2);
        for command in [
            ClientWsMessage::Play { position_sec: 1.0 },
            ClientWsMessage::Pause { position_sec: 1.0 },
            ClientWsMessage::Seek { position_sec: 1.0 },
            ClientWsMessage::SetRate { playback_rate: 2.0 },
            ClientWsMessage::ChangeEpisode { media: media() },
            ClientWsMessage::EndRoom,
        ] {
            assert_eq!(room.command(guest, command, t).unwrap_err().0, "forbidden");
        }
        room.command(
            host,
            ClientWsMessage::Play {
                position_sec: 100.0,
            },
            t,
        )
        .unwrap();
        room.command(host, ClientWsMessage::SetRate { playback_rate: 2.0 }, t)
            .unwrap();
        let five = t + SYNC_PERIOD;
        room.command(
            guest,
            ClientWsMessage::Heartbeat {
                position_sec: 1.0,
                is_buffering: true,
            },
            five,
        )
        .unwrap();
        assert_eq!(room.snapshot(five).position_sec, 110.0);
        room.command(
            host,
            ClientWsMessage::Heartbeat {
                position_sec: 99.0,
                is_buffering: true,
            },
            five,
        )
        .unwrap();
        let ten = five + SYNC_PERIOD;
        assert_eq!(room.snapshot(ten).position_sec, 99.0);
        room.command(
            host,
            ClientWsMessage::Heartbeat {
                position_sec: 99.0,
                is_buffering: false,
            },
            ten,
        )
        .unwrap();
        let fifteen = ten + SYNC_PERIOD;
        assert!(room.disconnect(host, current, fifteen));
        let snapshot = room.snapshot(fifteen + SYNC_PERIOD);
        assert_eq!(snapshot.position_sec, 109.0);
        assert!(!snapshot.is_playing);
        assert!(snapshot.host_deadline.is_some());
        assert!(!room.expired(fifteen + HOST_GRACE - Duration::from_secs(1)));
        assert!(room.expired(fifteen + HOST_GRACE));
    }

    #[tokio::test]
    async fn invalid_media_and_positions_do_not_change_room() {
        let host = Uuid::new_v4();
        let handle = RoomHandle::new("ABCD23".into(), host, media());
        let mut room = handle.room.lock().await;
        let now = Instant::now();
        room.join(host, "host".into(), Uuid::new_v4(), now);
        for id in [
            "https://cdn.test/data",
            "../secret",
            "2/SP",
            "1/a?token=abc",
            "",
        ] {
            let mut item = media();
            item.episode_id = id.into();
            assert!(validate_media(&item).is_err());
            assert!(room
                .command(host, ClientWsMessage::ChangeEpisode { media: item }, now)
                .is_err());
        }
        for position_sec in [-1.0, f64::INFINITY, f64::NAN] {
            assert!(room
                .command(host, ClientWsMessage::Seek { position_sec }, now)
                .is_err());
        }
        for playback_rate in [0.0, 5.0, f64::NAN] {
            assert!(room
                .command(host, ClientWsMessage::SetRate { playback_rate }, now)
                .is_err());
        }
        assert_eq!(room.snapshot(now).media.episode_id, "1/SP");
        assert_eq!(room.snapshot(now).position_sec, 0.0);
        assert_eq!(room.snapshot(now).playback_rate, 1.0);
    }

    type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

    async fn connect(url: &str, token: &str) -> Client {
        let mut req = url.into_client_request().unwrap();
        req.headers_mut()
            .insert("authorization", format!("Bearer {token}").parse().unwrap());
        connect_async(req).await.unwrap().0
    }

    async fn write(client: &mut Client, msg: Value) {
        client
            .send(ClientMessage::Text(msg.to_string().into()))
            .await
            .unwrap();
    }

    async fn read_until(client: &mut Client, predicate: impl Fn(&Value) -> bool) -> Value {
        timeout(Duration::from_secs(8), async {
            loop {
                let frame = client.next().await.unwrap().unwrap();
                if let ClientMessage::Text(text) = frame {
                    let event = serde_json::from_str::<Value>(&text).unwrap();
                    if predicate(&event) {
                        return event;
                    }
                }
            }
        })
        .await
        .expect("expected room event")
    }

    #[tokio::test]
    #[ignore = "requires disposable PostgreSQL at MOVEX_ROOM_TEST_DATABASE_URL"]
    async fn two_authenticated_websockets() {
        let db = PgPoolOptions::new()
            .connect(&std::env::var("MOVEX_ROOM_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        sqlx::migrate!("../../migrations").run(&db).await.unwrap();
        let state = AppState {
            db,
            rooms: Arc::new(DashMap::new()),
            config: Config {
                jwt_secret: Uuid::new_v4().simple().to_string(),
                ..Config::from_env()
            },
        };
        let app = Router::new()
            .route("/api/auth/register", post(auth::register))
            .route("/api/auth/logout", post(auth::logout))
            .route("/api/rooms", post(create_room))
            .route("/api/rooms/{code}", get(get_room))
            .route("/ws/rooms/{code}", get(ws_room))
            .with_state(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = reqwest::Client::new();
        let mut tokens = Vec::new();
        for _ in 0..2 {
            let res: Value = http.post(format!("http://{addr}/api/auth/register"))
                .json(&json!({"username": format!("room{}", &Uuid::new_v4().simple().to_string()[..12]), "password": "Local-Room-Test-327!"}))
                .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
            tokens.push(res["access_token"].as_str().unwrap().to_owned());
        }
        let created: CreateRoomResponse = http
            .post(format!("http://{addr}/api/rooms"))
            .bearer_auth(&tokens[0])
            .json(&media())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let code = created.room_code;
        let endpoint = format!("http://{addr}/api/rooms/{code}");
        let url = format!("ws://{addr}/ws/rooms/{code}");
        assert_eq!(http.get(&endpoint).send().await.unwrap().status(), 401);
        let fetched: WatchPartyState = http
            .get(&endpoint)
            .bearer_auth(&tokens[1])
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fetched.media.episode_id, "1/SP");
        let unauthorized = connect_async(format!("{url}?token={}", tokens[0]))
            .await
            .unwrap_err();
        assert!(
            matches!(unauthorized, tokio_tungstenite::tungstenite::Error::Http(r) if r.status() == 401)
        );

        let mut host = connect(&url, &tokens[0]).await;
        let mut guest = connect(&url, &tokens[1]).await;
        let initial = read_until(&mut guest, |e| {
            e["state"]["members"]
                .as_array()
                .is_some_and(|m| m.len() == 2)
        })
        .await;
        assert!(initial["state"]["host_deadline"].is_null());
        write(&mut guest, json!({"seq":1,"type":"end_room"})).await;
        read_until(&mut guest, |e| e["code"] == "forbidden").await;
        write(
            &mut host,
            json!({"seq":1,"type":"play","position_sec":12.0}),
        )
        .await;
        let playing = read_until(&mut guest, |e| e["state"]["is_playing"] == true).await;
        assert!(playing["state"]["event_id"].as_u64() > initial["state"]["event_id"].as_u64());
        write(&mut host, json!({"seq":1,"type":"end_room"})).await;
        read_until(&mut host, |e| e["code"] == "stale_command").await;
        write(
            &mut host,
            json!({"seq":2,"type":"seek","position_sec":40.0}),
        )
        .await;
        read_until(&mut guest, |e| {
            e["state"]["position_sec"]
                .as_f64()
                .is_some_and(|p| p >= 40.0)
        })
        .await;
        write(
            &mut host,
            json!({"seq":3,"type":"set_rate","playback_rate":1.5}),
        )
        .await;
        let rate = read_until(&mut guest, |e| e["state"]["playback_rate"] == 1.5).await;
        let periodic = read_until(&mut guest, |e| {
            e["state"]["event_id"].as_u64() > rate["state"]["event_id"].as_u64()
        })
        .await;
        assert!(
            periodic["state"]["position_sec"].as_f64() > rate["state"]["position_sec"].as_f64()
        );
        write(
            &mut host,
            json!({"seq":4,"type":"pause","position_sec":42.0}),
        )
        .await;
        read_until(&mut guest, |e| {
            e["state"]["is_playing"] == false && e["state"]["position_sec"] == 42.0
        })
        .await;
        let mut second = media();
        second.episode_id = "1/2".into();
        write(
            &mut host,
            json!({"seq":5,"type":"change_episode","media":second}),
        )
        .await;
        read_until(&mut guest, |e| e["state"]["media"]["episode_id"] == "1/2").await;
        drop(guest);
        let mut guest = connect(&url, &tokens[1]).await;
        assert_eq!(
            read_until(&mut guest, |e| e["type"] == "room_state").await["state"]["members"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        write(&mut host, json!({"seq":6,"type":"play","position_sec":6.0})).await;
        read_until(&mut guest, |e| e["state"]["is_playing"] == true).await;
        drop(host);
        let paused = read_until(&mut guest, |e| e["state"]["host_deadline"].is_string()).await;
        assert_eq!(paused["state"]["is_playing"], false);
        let mut returned = connect(&url, &tokens[0]).await;
        let restored = read_until(&mut returned, |e| e["type"] == "room_state").await;
        assert_eq!(
            restored["state"]["position_sec"],
            paused["state"]["position_sec"]
        );
        assert!(restored["state"]["host_deadline"].is_null());
        http.post(format!("http://{addr}/api/auth/logout"))
            .bearer_auth(&tokens[1])
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        read_until(&mut guest, |e| e["code"] == "unauthorized").await;
        write(&mut returned, json!({"seq":1,"type":"end_room"})).await;
        read_until(&mut returned, |e| e["reason"] == "host_ended").await;
        assert_eq!(
            http.get(&endpoint)
                .bearer_auth(&tokens[0])
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        server.abort();
    }

    #[tokio::test]
    async fn expired_host_deadline_closes_and_removes_room() {
        let state = AppState {
            db: PgPoolOptions::new()
                .connect_lazy("postgres://unused@localhost/unused")
                .unwrap(),
            config: Config::from_env(),
            rooms: Arc::new(DashMap::new()),
        };
        let code = "DEF234".to_owned();
        let handle = Arc::new(RoomHandle::new(code.clone(), Uuid::new_v4(), media()));
        let mut rx = handle.tx.subscribe();
        handle.room.lock().await.deadline = Some(Instant::now());
        state.rooms.insert(code.clone(), handle.clone());
        run_room(state.clone(), code.clone(), handle).await;
        assert!(!state.rooms.contains_key(&code));
        assert!(matches!(
            &*rx.recv().await.unwrap(),
            ServerWsMessage::RoomClosed {
                reason: RoomCloseReason::HostTimeout,
                ..
            }
        ));
    }
}
