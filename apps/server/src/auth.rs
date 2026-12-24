use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{FromRequestParts, State},
    http::{header::AUTHORIZATION, request::Parts},
    Json,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use movex_shared::{AuthRequest, AuthResponse, RefreshRequest, UserDto};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub username: String,
    pub token_type: String,
    pub exp: usize,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: Uuid,
    pub username: String,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Unauthorized("Missing Authorization header".into()))?;

        let token = header
            .strip_prefix("Bearer ")
            .ok_or_else(|| AppError::Unauthorized("Invalid Bearer token format".into()))?;

        decode_access_token(token, &state.config.jwt_secret)
    }
}

pub fn decode_access_token(token: &str, secret: &str) -> Result<AuthUser, AppError> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::Unauthorized("Invalid or expired token".into()))?;

    if data.claims.token_type != "access" {
        return Err(AppError::Unauthorized("Expected access token".into()));
    }

    Ok(AuthUser {
        user_id: data.claims.sub,
        username: data.claims.username,
    })
}

fn issue_tokens(user: &UserDto, secret: &str) -> Result<(String, String), AppError> {
    let now = Utc::now();
    let access_claims = Claims {
        sub: user.id,
        username: user.username.clone(),
        token_type: "access".into(),
        exp: (now + Duration::hours(2)).timestamp() as usize,
    };
    let refresh_claims = Claims {
        sub: user.id,
        username: user.username.clone(),
        token_type: "refresh".into(),
        exp: (now + Duration::days(30)).timestamp() as usize,
    };

    let key = EncodingKey::from_secret(secret.as_bytes());
    let access = encode(&Header::default(), &access_claims, &key)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let refresh = encode(&Header::default(), &refresh_claims, &key)
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok((access, refresh))
}

pub async fn register(
    State(state): State<AppState>,
    Json(req): Json<AuthRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    let username = req.username.trim().to_string();
    if username.len() < 3 || req.password.len() < 6 {
        return Err(AppError::BadRequest(
            "Username must be >= 3 chars and password >= 6 chars".into(),
        ));
    }

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(req.password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(e.to_string()))?
        .to_string();

    let user_id = Uuid::new_v4();
    let row = sqlx::query_as::<_, (Uuid, String, chrono::DateTime<Utc>)>(
        r#"
        INSERT INTO users (id, username, password_hash)
        VALUES ($1, $2, $3)
        RETURNING id, username, created_at
        "#,
    )
    .bind(user_id)
    .bind(&username)
    .bind(&password_hash)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(db_err) = &e {
            if db_err.is_unique_violation() {
                return AppError::Conflict("Username already taken".into());
            }
        }
        AppError::Database(e)
    })?;

    let user = UserDto {
        id: row.0,
        username: row.1,
        created_at: row.2,
    };
    let (access_token, refresh_token) = issue_tokens(&user, &state.config.jwt_secret)?;

    Ok(Json(AuthResponse {
        access_token,
        refresh_token,
        user,
    }))
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<AuthRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    let row = sqlx::query_as::<_, (Uuid, String, String, chrono::DateTime<Utc>)>(
        r#"
        SELECT id, username, password_hash, created_at
        FROM users
        WHERE username = $1
        "#,
    )
    .bind(req.username.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid username or password".into()))?;

    let parsed_hash = PasswordHash::new(&row.2)
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Argon2::default()
        .verify_password(req.password.as_bytes(), &parsed_hash)
        .map_err(|_| AppError::Unauthorized("Invalid username or password".into()))?;

    let user = UserDto {
        id: row.0,
        username: row.1,
        created_at: row.3,
    };
    let (access_token, refresh_token) = issue_tokens(&user, &state.config.jwt_secret)?;

    Ok(Json(AuthResponse {
        access_token,
        refresh_token,
        user,
    }))
}

pub async fn refresh(
    State(state): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    let data = decode::<Claims>(
        &req.refresh_token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::Unauthorized("Invalid or expired refresh token".into()))?;

    if data.claims.token_type != "refresh" {
        return Err(AppError::Unauthorized("Expected refresh token".into()));
    }

    let row = sqlx::query_as::<_, (Uuid, String, chrono::DateTime<Utc>)>(
        "SELECT id, username, created_at FROM users WHERE id = $1",
    )
    .bind(data.claims.sub)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("User not found".into()))?;

    let user = UserDto {
        id: row.0,
        username: row.1,
        created_at: row.2,
    };
    let (access_token, refresh_token) = issue_tokens(&user, &state.config.jwt_secret)?;

    Ok(Json(AuthResponse {
        access_token,
        refresh_token,
        user,
    }))
}

pub async fn me(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<UserDto>, AppError> {
    let row = sqlx::query_as::<_, (Uuid, String, chrono::DateTime<Utc>)>(
        "SELECT id, username, created_at FROM users WHERE id = $1",
    )
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    Ok(Json(UserDto {
        id: row.0,
        username: row.1,
        created_at: row.2,
    }))
}
