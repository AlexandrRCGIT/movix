use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use movex_shared::{
    AnimeListStatus, UpdateWatchProgressRequest, UpsertAnimeListRequest, UserAnimeListItem,
    WatchHistoryItem,
};

use crate::{auth::AuthUser, error::AppError, state::AppState};

fn parse_status(s: &str) -> AnimeListStatus {
    match s {
        "watching" => AnimeListStatus::Watching,
        "planned" => AnimeListStatus::Planned,
        "completed" => AnimeListStatus::Completed,
        "dropped" => AnimeListStatus::Dropped,
        _ => AnimeListStatus::OnHold,
    }
}

pub async fn get_lists(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<UserAnimeListItem>>, AppError> {
    let rows = sqlx::query_as::<_, (String, String, String, DateTime<Utc>)>(
        r#"
        SELECT provider, anime_id, status, updated_at
        FROM user_anime_lists
        WHERE user_id = $1
        ORDER BY updated_at DESC
        "#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await?;

    let items = rows
        .into_iter()
        .map(
            |(provider, anime_id, status, updated_at)| UserAnimeListItem {
                provider,
                anime_id,
                status: parse_status(&status),
                updated_at,
            },
        )
        .collect();

    Ok(Json(items))
}

pub async fn upsert_list(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpsertAnimeListRequest>,
) -> Result<Json<UserAnimeListItem>, AppError> {
    let row = sqlx::query_as::<_, (String, String, String, DateTime<Utc>)>(
        r#"
        INSERT INTO user_anime_lists (user_id, provider, anime_id, status, updated_at)
        VALUES ($1, $2, $3, $4, now())
        ON CONFLICT (user_id, provider, anime_id)
        DO UPDATE SET status = EXCLUDED.status, updated_at = now()
        RETURNING provider, anime_id, status, updated_at
        "#,
    )
    .bind(auth.user_id)
    .bind(&req.provider)
    .bind(&req.anime_id)
    .bind(req.status.as_str())
    .fetch_one(&state.db)
    .await?;

    Ok(Json(UserAnimeListItem {
        provider: row.0,
        anime_id: row.1,
        status: parse_status(&row.2),
        updated_at: row.3,
    }))
}

pub async fn delete_list_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((provider, anime_id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    sqlx::query(
        "DELETE FROM user_anime_lists WHERE user_id = $1 AND provider = $2 AND anime_id = $3",
    )
    .bind(auth.user_id)
    .bind(&provider)
    .bind(&anime_id)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "deleted": true })))
}

pub async fn get_history(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<WatchHistoryItem>>, AppError> {
    let rows = sqlx::query_as::<_, (String, String, i32, f64, f64, bool, DateTime<Utc>)>(
        r#"
        SELECT provider, anime_id, episode_number, position_sec, duration_sec, is_watched, updated_at
        FROM watch_history
        WHERE user_id = $1
        ORDER BY updated_at DESC
        LIMIT 100
        "#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await?;

    let items = rows
        .into_iter()
        .map(
            |(
                provider,
                anime_id,
                episode_number,
                position_sec,
                duration_sec,
                is_watched,
                updated_at,
            )| {
                WatchHistoryItem {
                    provider,
                    anime_id,
                    episode_number,
                    position_sec,
                    duration_sec,
                    is_watched,
                    updated_at,
                }
            },
        )
        .collect();

    Ok(Json(items))
}

pub async fn upsert_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateWatchProgressRequest>,
) -> Result<Json<WatchHistoryItem>, AppError> {
    let is_watched = req.duration_sec > 0.0 && (req.position_sec / req.duration_sec) >= 0.90;

    let row = sqlx::query_as::<_, (String, String, i32, f64, f64, bool, DateTime<Utc>)>(
        r#"
        INSERT INTO watch_history (user_id, provider, anime_id, episode_number, position_sec, duration_sec, is_watched, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, now())
        ON CONFLICT (user_id, provider, anime_id, episode_number)
        DO UPDATE SET
            position_sec = EXCLUDED.position_sec,
            duration_sec = EXCLUDED.duration_sec,
            is_watched = watch_history.is_watched OR EXCLUDED.is_watched,
            updated_at = now()
        RETURNING provider, anime_id, episode_number, position_sec, duration_sec, is_watched, updated_at
        "#,
    )
    .bind(auth.user_id)
    .bind(&req.provider)
    .bind(&req.anime_id)
    .bind(req.episode_number)
    .bind(req.position_sec)
    .bind(req.duration_sec)
    .bind(is_watched)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(WatchHistoryItem {
        provider: row.0,
        anime_id: row.1,
        episode_number: row.2,
        position_sec: row.3,
        duration_sec: row.4,
        is_watched: row.5,
        updated_at: row.6,
    }))
}
