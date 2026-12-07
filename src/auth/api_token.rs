use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde_json::json;
use sqlx::{Row, SqlitePool};

use crate::app::AppState;
use crate::auth::session::{generate_random_token, hash_session_token};
use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct ApiUser {
    pub id: i64,
    pub username: String,
    pub timezone: String,
    pub token_id: i64,
}

#[derive(Debug, Clone)]
pub struct ApiTokenInfo {
    pub id: i64,
    pub name: String,
    pub token_prefix: String,
    pub last_used_at: Option<String>,
    pub created_at: String,
}

pub async fn create_api_token(
    pool: &SqlitePool,
    user_id: i64,
    name: &str,
) -> Result<(String, ApiTokenInfo), AppError> {
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.chars().count() > 64 {
        return Err(AppError::BadRequest(
            "Token name must be between 1 and 64 characters.".to_string(),
        ));
    }

    let raw_token = format!("dn_{}", generate_random_token());
    let token_hash = hash_session_token(&raw_token);
    let token_prefix: String = raw_token.chars().take(11).collect();
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "INSERT INTO api_tokens (user_id, name, token_hash, token_prefix, created_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(clean_name)
    .bind(&token_hash)
    .bind(&token_prefix)
    .bind(&now)
    .execute(pool)
    .await?;

    let info = ApiTokenInfo {
        id: res.last_insert_rowid(),
        name: clean_name.to_string(),
        token_prefix,
        last_used_at: None,
        created_at: now,
    };

    Ok((raw_token, info))
}

pub async fn list_api_tokens(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<ApiTokenInfo>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name, token_prefix, last_used_at, created_at
         FROM api_tokens
         WHERE user_id = ?
         ORDER BY id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(ApiTokenInfo {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            token_prefix: row.try_get("token_prefix")?,
            last_used_at: row.try_get("last_used_at")?,
            created_at: row.try_get("created_at")?,
        });
    }
    Ok(out)
}

pub async fn revoke_api_token(
    pool: &SqlitePool,
    user_id: i64,
    token_id: i64,
) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
        .bind(token_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

impl FromRequestParts<AppState> for ApiUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(auth_val) = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        else {
            return Err(unauthorized_json("Missing Authorization: Bearer token."));
        };

        let Some(raw_token) = auth_val.strip_prefix("Bearer ").map(str::trim) else {
            return Err(unauthorized_json(
                "Invalid Authorization scheme; expected Bearer.",
            ));
        };

        if raw_token.is_empty() {
            return Err(unauthorized_json("Empty Bearer token."));
        }

        let token_hash = hash_session_token(raw_token);
        let row = sqlx::query(
            "SELECT t.id AS token_id, u.id AS user_id, u.username, u.timezone
             FROM api_tokens t
             INNER JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Database error" })),
            )
                .into_response()
        })?;

        let Some(row) = row else {
            return Err(unauthorized_json("Invalid or revoked API token."));
        };

        let token_id: i64 = row.try_get("token_id").unwrap_or(0);
        let now = Utc::now().to_rfc3339();
        let _ = sqlx::query("UPDATE api_tokens SET last_used_at = ? WHERE id = ?")
            .bind(&now)
            .bind(token_id)
            .execute(&state.pool)
            .await;

        Ok(ApiUser {
            id: row.try_get("user_id").unwrap_or(0),
            username: row.try_get("username").unwrap_or_default(),
            timezone: row
                .try_get("timezone")
                .unwrap_or_else(|_| "Europe/Istanbul".to_string()),
            token_id,
        })
    }
}

fn unauthorized_json(msg: &str) -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": msg }))).into_response()
}
