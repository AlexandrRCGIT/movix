use axum::{extract::Query, http::StatusCode};
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use movex_shared::{validate_library_patch, LibraryChanges, LibraryOperation, LibraryRecord};
use movex_shared::{
    AnimeListStatus, UpdateWatchProgressRequest, UpsertAnimeListRequest, UserAnimeListItem,
    WatchHistoryItem,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{auth::AuthUser, error::AppError, state::AppState};

use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

// Legacy REST handlers and the sync protocol serialize writes under the same account lock.
async fn writer(state: &AppState, user: Uuid) -> Result<Transaction<'_, Postgres>, AppError> {
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR UPDATE")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

async fn legacy_record(
    tx: &mut PgConnection,
    user: Uuid,
    provider: &str,
    id: &str,
) -> Result<LibraryRecord, AppError> {
    if provider.is_empty() || id.is_empty() || provider.len() + id.len() > 511 {
        return Err(AppError::BadRequest("Invalid title".into()));
    }
    let fallback = format!("{provider}:{id}");
    let row = sqlx::query_as::<_, RecordRow>(
        "SELECT title_id,revision,fields FROM library_current WHERE user_id=$1 AND ((provider=$2 AND anime_id=$3) OR title_id=$4)
         ORDER BY (provider=$2 AND anime_id=$3) DESC NULLS LAST,revision DESC LIMIT 1")
        .bind(user)
    .bind(provider)
    .bind(id)
    .bind(&fallback)
    .fetch_optional(&mut *tx).await?;
    Ok(row.map(record).unwrap_or_else(|| LibraryRecord {
        title_id: fallback,
        ..Default::default()
    }))
}

async fn append(
    tx: &mut PgConnection,
    user: Uuid,
    current: &mut LibraryRecord,
) -> Result<(), AppError> {
    current.revision = sqlx::query_scalar(
        "INSERT INTO library_changes(user_id,revision,title_id,fields)
         SELECT $1,COALESCE(MAX(revision),0)+1,$2,$3 FROM library_changes WHERE user_id=$1 RETURNING revision"
    )
    .bind(user)
    .bind(&current.title_id)
    .bind(sqlx::types::Json(&current.fields))
    .fetch_one(&mut *tx).await?;
    Ok(())
}

pub async fn get_lists(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<UserAnimeListItem>>, AppError> {
    let rows = sqlx::query_as::<_,(String,String,sqlx::types::Json<AnimeListStatus>,DateTime<Utc>)>(
        "SELECT provider,anime_id,fields->'status',updated_at FROM library_current WHERE user_id=$1 AND provider IS NOT NULL AND anime_id IS NOT NULL AND fields ? 'status' ORDER BY updated_at DESC")
        .bind(auth.user_id)
    .fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(provider, anime_id, status, updated_at)| UserAnimeListItem {
                    provider,
                    anime_id,
                    status: status.0,
                    updated_at,
                },
            )
            .collect(),
    ))
}

pub async fn upsert_list(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpsertAnimeListRequest>,
) -> Result<Json<UserAnimeListItem>, AppError> {
    let mut tx = writer(&state, auth.user_id).await?;
    let mut current = legacy_record(&mut tx, auth.user_id, &req.provider, &req.anime_id).await?;
    current.fields.insert(
        "legacy".into(),
        json!({"provider":req.provider,"anime_id":req.anime_id}),
    );
    current.fields.insert("status".into(), json!(req.status));
    append(&mut tx, auth.user_id, &mut current).await?;
    tx.commit().await?;
    Ok(Json(UserAnimeListItem {
        provider: req.provider,
        anime_id: req.anime_id,
        status: req.status,
        updated_at: Utc::now(),
    }))
}

pub async fn delete_list_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((provider, id)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    let mut tx = writer(&state, auth.user_id).await?;
    let mut current = legacy_record(&mut tx, auth.user_id, &provider, &id).await?;
    if current.fields.remove("status").is_some() {
        if current.fields.len() == 1 && current.fields.contains_key("legacy") {
            current.fields.clear();
        }
        append(&mut tx, auth.user_id, &mut current).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"deleted":true})))
}

pub async fn get_history(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<WatchHistoryItem>>, AppError> {
    let rows = sqlx::query_as::<_,(String,String,Value,DateTime<Utc>)>(
        "SELECT provider,anime_id,e.value,updated_at FROM library_current c CROSS JOIN LATERAL jsonb_each(c.fields) e
        WHERE user_id=$1 AND provider IS NOT NULL AND anime_id IS NOT NULL AND
        (e.key LIKE 'episode:%' OR (e.key='progress' AND NOT EXISTS(SELECT 1 FROM jsonb_object_keys(c.fields) k WHERE k LIKE 'episode:%')))
        ORDER BY CASE WHEN jsonb_typeof(e.value->'updated_at')='number' THEN (e.value->>'updated_at')::numeric ELSE extract(epoch from updated_at) END DESC LIMIT 100")
        .bind(auth.user_id)
    .fetch_all(&state.db).await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|(provider, anime_id, p, t)| {
                Some(WatchHistoryItem {
                    provider,
                    anime_id,
                    episode_number: p["episode"]
                        .as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .or_else(|| p["episode"].as_str()?.parse().ok())?,
                    position_sec: p["position_sec"].as_f64().unwrap_or_default(),
                    duration_sec: p["duration_sec"].as_f64().unwrap_or_default(),
                    is_watched: p["watched"].as_bool().unwrap_or_default(),
                    updated_at: p["updated_at"]
                        .as_i64()
                        .and_then(|secs| DateTime::from_timestamp(secs, 0))
                        .unwrap_or(t),
                })
            })
            .collect(),
    ))
}

pub async fn upsert_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateWatchProgressRequest>,
) -> Result<Json<WatchHistoryItem>, AppError> {
    if req.episode_number < 0 || req.position_sec < 0. || req.duration_sec < 0. {
        return Err(AppError::BadRequest("Invalid progress".into()));
    }
    let mut tx = writer(&state, auth.user_id).await?;
    let mut current = legacy_record(&mut tx, auth.user_id, &req.provider, &req.anime_id).await?;
    let episode = format!("episode:1:{}", req.episode_number);
    let is_watched = current
        .fields
        .get(&episode)
        .is_some_and(|p| p["watched"] == true)
        || req.duration_sec > 0. && req.position_sec / req.duration_sec >= 0.9;
    let updated_at = Utc::now();
    let progress = json!({"episode":req.episode_number,"season":1,"position_sec":req.position_sec,"duration_sec":req.duration_sec,"watched":is_watched,"updated_at":updated_at.timestamp()});
    current.fields.insert(
        "legacy".into(),
        json!({"provider":req.provider,"anime_id":req.anime_id}),
    );
    current.fields.insert("progress".into(), progress.clone());
    current.fields.insert(episode, progress);
    append(&mut tx, auth.user_id, &mut current).await?;
    tx.commit().await?;
    Ok(Json(WatchHistoryItem {
        provider: req.provider,
        anime_id: req.anime_id,
        episode_number: req.episode_number,
        position_sec: req.position_sec,
        duration_sec: req.duration_sec,
        is_watched,
        updated_at,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeCursor {
    #[serde(default)]
    after: i64,
}

type RecordRow = (String, i64, sqlx::types::Json<Map<String, Value>>);

fn record((title_id, revision, sqlx::types::Json(fields)): RecordRow) -> LibraryRecord {
    LibraryRecord {
        title_id,
        revision,
        fields,
    }
}

pub async fn changes(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(cursor): Query<ChangeCursor>,
) -> Result<Json<LibraryChanges>, AppError> {
    if cursor.after < 0 {
        return Err(AppError::BadRequest("Invalid revision".into()));
    }
    let mut records: Vec<_> = sqlx::query_as::<_,RecordRow>(
        "SELECT title_id,revision,fields FROM library_changes WHERE user_id=$1 AND revision>$2 ORDER BY revision LIMIT 101"
    )
    .bind(auth.user_id)
    .bind(cursor.after)
    .fetch_all(&state.db).await?
    .into_iter().map(record).collect();
    let has_more = records.len() > 100;
    records.truncate(100);
    Ok(Json(LibraryChanges { records, has_more }))
}

pub async fn apply_operation(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(op): Json<LibraryOperation>,
) -> Result<(StatusCode, Json<LibraryRecord>), AppError> {
    if op.title_id.trim().is_empty()
        || op.title_id.len() > 512
        || op.base_revision < 0
        || !validate_library_patch(&op.patch)
    {
        return Err(AppError::BadRequest("Invalid library operation".into()));
    }
    let mut tx = writer(&state, auth.user_id).await?;
    let request = serde_json::json!(&op);
    if let Some((title_id,revision,fields,original)) = sqlx::query_as::<_,(String,i64,sqlx::types::Json<Map<String,Value>>,Value)>(
        "SELECT c.title_id,c.revision,c.fields,o.request FROM library_operations o JOIN library_changes c USING(user_id,revision) WHERE o.user_id=$1 AND o.operation_id=$2"
    )
    .bind(auth.user_id)
    .bind(op.operation_id)
    .fetch_optional(&mut *tx).await? {
        if original != request { return Err(AppError::BadRequest("Operation ID already used".into())); }
        return Ok((StatusCode::OK, Json(record((title_id,revision,fields)))));
    }
    let mut current = sqlx::query_as::<_,RecordRow>(
        "SELECT title_id,revision,fields FROM library_changes WHERE user_id=$1 AND title_id=$2 ORDER BY revision DESC LIMIT 1"
    )
    .bind(auth.user_id)
    .bind(&op.title_id)
    .fetch_optional(&mut *tx).await?
    .map(record)
        .unwrap_or_else(|| LibraryRecord { title_id:op.title_id.clone(), ..Default::default() });
    if current.revision != op.base_revision {
        return Ok((StatusCode::CONFLICT, Json(current)));
    }
    for (field, v) in op.patch {
        if v.is_null() {
            current.fields.remove(&field);
        } else {
            current.fields.insert(field, v);
        }
    }
    append(&mut tx, auth.user_id, &mut current).await?;
    sqlx::query(
        "INSERT INTO library_operations(user_id,operation_id,revision,request) VALUES($1,$2,$3,$4)",
    )
    .bind(auth.user_id)
    .bind(op.operation_id)
    .bind(current.revision)
    .bind(request)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::OK, Json(current)))
}
