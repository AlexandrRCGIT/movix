mod auth;
mod catalog;
mod config;
mod error;
mod media;
mod providers;
mod publication;
mod routes;
#[cfg(test)]
mod simulation;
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

    let mut config = Config::from_env();
    let provider = routes::kodik::KodikState {
        http: reqwest::Client::builder()
            .user_agent(concat!("AnimeView/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(8))
            .build()?,
        token: config.kodik_api_token.take(),
        api_origin: routes::kodik::configured_origin("KODIK_API_BASE")?
            .unwrap_or_else(|| routes::kodik::DEFAULT_API.into()),
        player_origin: routes::kodik::configured_origin("KODIK_PLAYER_BASE")?,
    };
    providers::init(provider.player_origin.as_deref())?;
    let production = std::env::var("MOVEX_ENV").as_deref() == Ok("production");
    if production
        && (config.jwt_secret.len() < 32
            || config.jwt_secret == "change-me-to-a-long-random-secret")
    {
        return Err("Configure a private JWT_SECRET of at least 32 bytes".into());
    }
    let media = media::router().await?;
    let publications = publication::router().await?;
    let catalog = catalog::Catalog::start(provider.clone());
    let app = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({ "status": "ok" })) }),
        )
        .route("/api/v1/providers/config", get(providers::config));
    let app = if production {
        app
    } else {
        app.route("/api/kodik/search", get(routes::kodik::search))
            .route("/api/kodik/list", get(routes::kodik::list))
    };
    let origins = std::env::var("MOVEX_CORS_ORIGINS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            let mut list =
                "tauri://localhost,http://tauri.localhost,https://tauri.localhost".to_string();
            if !production {
                list.push_str(",http://localhost:1420");
            }
            list
        });
    let cors = CorsLayer::permissive().allow_origin(
        origins
            .split(',')
            .map(|s| s.trim().parse::<axum::http::HeaderValue>())
            .collect::<Result<Vec<_>, _>>()?,
    );
    let app = app
        .with_state(provider)
        .route("/api/catalog", get(catalog::get_catalog))
        .with_state(catalog)
        .merge(media)
        .merge(publications)
        .layer(cors.clone());

    // A standalone desktop installation can run the provider without a database.
    if std::env::args().skip(1).any(|arg| arg == "--kodik-only") {
        let listener =
            tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, config.port)).await?;
        tracing::info!("AnimeView Kodik listening on {}", listener.local_addr()?);
        axum::serve(listener, app).await?;
        return Ok(());
    }

    let db = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;

    sqlx::migrate!("../../migrations").run(&db).await?;
    tracing::info!("Database migrations applied");

    let app_state = AppState {
        db,
        config: config.clone(),
        rooms: Arc::new(DashMap::new()),
    };

    let services = Router::new()
        .route(
            "/ready",
            get(
                |axum::extract::State(state): axum::extract::State<AppState>| async move {
                    if publication::ready()
                        && sqlx::query("SELECT 1").execute(&state.db).await.is_ok()
                    {
                        axum::http::StatusCode::OK
                    } else {
                        axum::http::StatusCode::SERVICE_UNAVAILABLE
                    }
                },
            ),
        )
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/library/changes", get(routes::library::changes))
        .route(
            "/api/library/operations",
            post(routes::library::apply_operation),
        )
        .route("/api/auth/refresh", post(auth::refresh))
        .route("/api/auth/me", get(auth::me))
        .route(
            "/api/lists",
            get(routes::library::get_lists).put(routes::library::upsert_list),
        )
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
        .with_state(app_state);

    let app = app
        .merge(services.layer(cors))
        .layer(TraceLayer::new_for_http());

    let addr = format!("{}:{}", config.host, config.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("AnimeView server listening on {addr}");
    axum::serve(listener, app).await?;

    Ok(())
}
