mod auth;
mod config;
mod error;
mod routes;
mod state;

use axum::{
    routing::{delete, get, post},
    Json, Router,
};
use dashmap::DashMap;
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::{config::Config, state::AppState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "movex_server=debug,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = Config::from_env();

    let db = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;

    sqlx::migrate!("../../migrations").run(&db).await?;
    tracing::info!("Database migrations applied");

    let app_state = AppState {
        db,
        config: config.clone(),
        http: reqwest::Client::new(),
        rooms: Arc::new(DashMap::new()),
    };

    let app = Router::new()
        .route("/health", get(|| async { Json(serde_json::json!({ "status": "ok" })) }))
        .route("/api/kodik/search", get(routes::kodik::search))
        .route("/api/kodik/list", get(routes::kodik::list))
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/refresh", post(auth::refresh))
        .route("/api/auth/me", get(auth::me))
        .route("/api/lists", get(routes::library::get_lists).put(routes::library::upsert_list))
        .route(
            "/api/lists/{provider}/{anime_id}",
            delete(routes::library::delete_list_item),
        )
        .route(
            "/api/history",
            get(routes::library::get_history).put(routes::library::upsert_history),
        )
        .route("/api/rooms", post(routes::watch_party::create_room))
        .route("/api/rooms/{code}", get(routes::watch_party::get_room))
        .route("/ws/rooms/{code}", get(routes::watch_party::ws_room))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(app_state);

    let addr = format!("{}:{}", config.host, config.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("MoveX server listening on {addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
