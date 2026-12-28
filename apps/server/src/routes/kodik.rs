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
    pub api_origin: String,
    pub player_origin: Option<String>,
}

pub const DEFAULT_API: &str = "https://v1.kod-api.com";

pub fn configured_origin(key: &str) -> Result<Option<String>, String> {
    let value = std::env::var(key).unwrap_or_default();
    if value.trim().is_empty() {
        return Ok(None);
    }
    https_origin(value.trim())
        .map(Some)
        .ok_or_else(|| format!("{key} must be an HTTPS origin without credentials, path or query"))
}

fn https_origin(value: &str) -> Option<String> {
    let url = reqwest::Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.domain().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none())
    .then(|| url.origin().ascii_serialization())
}

fn public_response(mut body: Value, state: &KodikState) -> Json<Value> {
    let next = crate::catalog::next_cursor(&body).unwrap_or_default();
    if let Some(map) = body.as_object_mut() {
        map.remove("prev_page");
        map.remove("next_page");
        if !next.is_empty() {
            map.insert("next".into(), Value::String(next));
        }
        if let Some(origin) = &state.player_origin {
            map.insert("player_origin".into(), Value::String(origin.clone()));
        }
    }
    Json(body)
}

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
        .get(format!("{}/search", state.api_origin))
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

    Ok(public_response(body, &state))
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
        .get(format!("{}/list", state.api_origin))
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

    Ok(public_response(body, &state))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_https_origins() {
        assert_eq!(
            https_origin("https://new.example/").as_deref(),
            Some("https://new.example")
        );
        for bad in [
            "http://new.example",
            "https://user@new.example",
            "https://new.example/api",
            "https://new.example?token=bad",
            "https://new.example#frag",
        ] {
            assert!(https_origin(bad).is_none());
        }
    }
}
