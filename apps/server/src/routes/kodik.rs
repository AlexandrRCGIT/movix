use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::Value;

use crate::error::AppError;

#[derive(Clone)]
pub struct KodikState {
    pub http: reqwest::Client,
    pub token: Option<String>,
}

pub(crate) const KODIK_API_BASE: &str = "https://v1.kod-api.com";

#[derive(Debug, Deserialize)]
pub struct KodikSearchQuery {
    pub title: Option<String>,
    pub id: Option<String>,
    pub shikimori_id: Option<String>,
    pub kinopoisk_id: Option<String>,
    pub types: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct KodikListQuery {
    pub types: Option<String>,
    pub limit: Option<u32>,
    pub next: Option<String>,
}

fn require_token(state: &KodikState) -> Result<&str, AppError> {
    state
        .token
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("KODIK_API_TOKEN is not configured on server".into()))
}

pub async fn search(
    State(state): State<KodikState>,
    Query(q): Query<KodikSearchQuery>,
) -> Result<Json<Value>, AppError> {
    let token = require_token(&state)?;
    let limit = q.limit.unwrap_or(100).min(100).to_string();
    let types = q
        .types
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "anime,anime-serial".to_string());

    let mut params: Vec<(&str, String)> = vec![
        ("token", token.to_string()),
        ("types", types),
        ("with_episodes_data", "true".to_string()),
        ("with_material_data", "true".to_string()),
        ("limit", limit),
    ];

    if let Some(id) = q.id {
        params.push(("id", id));
    }
    if let Some(title) = q.title.filter(|s| !s.trim().is_empty()) {
        params.push(("title", title));
    }
    if let Some(shiki) = q.shikimori_id.filter(|s| !s.trim().is_empty()) {
        params.push(("shikimori_id", shiki));
    }
    if let Some(kp) = q.kinopoisk_id.filter(|s| !s.trim().is_empty()) {
        params.push(("kinopoisk_id", kp));
    }

    if params.len() == 5 {
        return Err(AppError::BadRequest(
            "Provide title, shikimori_id, or kinopoisk_id for Kodik search".into(),
        ));
    }

    let resp = state
        .http
        .get(format!("{KODIK_API_BASE}/search"))
        .query(&params)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Kodik request failed: {}", e.without_url())))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::Internal(format!("Kodik API HTTP {status}")));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("Invalid Kodik JSON: {}", e.without_url())))?;

    let next = crate::catalog::next_cursor(&body).unwrap_or_default();
    let mut body = body;
    if let Some(map) = body.as_object_mut() {
        map.remove("prev_page");
        map.remove("next_page");
        if !next.is_empty() {
            map.insert("next".into(), Value::String(next));
        }
    }
    Ok(Json(body))
}

pub async fn list(
    State(state): State<KodikState>,
    Query(q): Query<KodikListQuery>,
) -> Result<Json<Value>, AppError> {
    let token = require_token(&state)?;
    let limit = q.limit.unwrap_or(100).min(100).to_string();
    let types = q
        .types
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "anime,anime-serial".to_string());

    let mut params: Vec<(&str, String)> = vec![
        ("token", token.to_string()),
        ("types", types),
        ("with_episodes_data", "true".to_string()),
        ("with_material_data", "true".to_string()),
        ("has_field", "kinopoisk_id".to_string()),
        ("limit", limit),
    ];

    if let Some(next) = q.next.filter(|s| !s.trim().is_empty()) {
        params.push(("next", next));
    }

    let resp = state
        .http
        .get(format!("{KODIK_API_BASE}/list"))
        .query(&params)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Kodik request failed: {}", e.without_url())))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::Internal(format!("Kodik API HTTP {status}")));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("Invalid Kodik JSON: {}", e.without_url())))?;

    let next = crate::catalog::next_cursor(&body).unwrap_or_default();
    let mut body = body;
    if let Some(map) = body.as_object_mut() {
        map.remove("prev_page");
        map.remove("next_page");
        if !next.is_empty() {
            map.insert("next".into(), Value::String(next));
        }
    }
    Ok(Json(body))
}
