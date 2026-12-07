use axum::extract::FromRequestParts;
use axum::http::header::SET_COOKIE;
use axum::http::request::Parts;
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::CookieJar;
use chrono::{Duration, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};

use crate::app::AppState;
use crate::error::AppError;

pub const SESSION_COOKIE_NAME: &str = "daynode_session";

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub timezone: String,
    pub theme: String,
    pub session_id: String,
    pub csrf_token: String,
}

pub fn generate_random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_session_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub async fn has_any_user(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    Ok(count > 0)
}

pub async fn create_session(
    pool: &SqlitePool,
    user_id: i64,
    session_days: i64,
) -> Result<(String, String), AppError> {
    let raw_token = generate_random_token();
    let session_id = hash_session_token(&raw_token);
    let csrf_token = generate_random_token();
    let now = Utc::now();
    let expires_at = now + Duration::days(session_days);

    let now_str = now.to_rfc3339();
    let expires_str = expires_at.to_rfc3339();

    // Opportunistically clean expired sessions for this user.
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(&now_str)
        .execute(pool)
        .await?;

    sqlx::query(
        "INSERT INTO sessions (id, user_id, csrf_token, expires_at, created_at, last_seen_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&session_id)
    .bind(user_id)
    .bind(&csrf_token)
    .bind(&expires_str)
    .bind(&now_str)
    .bind(&now_str)
    .execute(pool)
    .await?;

    Ok((raw_token, csrf_token))
}

pub async fn get_session_user(
    pool: &SqlitePool,
    raw_token: &str,
) -> Result<Option<AuthUser>, AppError> {
    let session_id = hash_session_token(raw_token);
    let now_str = Utc::now().to_rfc3339();

    let row = sqlx::query(
        "SELECT s.id AS session_id, s.csrf_token, s.expires_at,
                u.id AS user_id, u.username, u.timezone, u.theme
         FROM sessions s
         INNER JOIN users u ON u.id = s.user_id
         WHERE s.id = ?",
    )
    .bind(&session_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let expires_at: String = row.try_get("expires_at")?;
    if expires_at <= now_str {
        let _ = delete_session(pool, &session_id).await;
        return Ok(None);
    }

    Ok(Some(AuthUser {
        id: row.try_get("user_id")?,
        username: row.try_get("username")?,
        timezone: row.try_get("timezone")?,
        theme: row.try_get("theme")?,
        session_id: row.try_get("session_id")?,
        csrf_token: row.try_get("csrf_token")?,
    }))
}

pub async fn delete_session(pool: &SqlitePool, session_id: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM sessions WHERE id = ?")
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub fn session_cookie_header(
    raw_token: &str,
    session_days: i64,
    secure: bool,
) -> Result<HeaderValue, AppError> {
    let max_age = session_days * 86_400;
    let secure_attr = if secure { "; Secure" } else { "" };
    let val = format!(
        "{SESSION_COOKIE_NAME}={raw_token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure_attr}"
    );
    HeaderValue::from_str(&val)
        .map_err(|e| AppError::Internal(format!("invalid cookie header: {e}")))
}

pub fn clear_session_cookie_header(secure: bool) -> Result<HeaderValue, AppError> {
    let secure_attr = if secure { "; Secure" } else { "" };
    let val =
        format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure_attr}");
    HeaderValue::from_str(&val)
        .map_err(|e| AppError::Internal(format!("invalid cookie header: {e}")))
}

pub fn attach_cookie(mut response: Response, cookie: HeaderValue) -> Response {
    response.headers_mut().append(SET_COOKIE, cookie);
    response
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
            match get_session_user(&state.pool, cookie.value()).await {
                Ok(Some(user)) => return Ok(user),
                Ok(None) => {}
                Err(err) => return Err(err.into_response()),
            }
        }

        let target = match has_any_user(&state.pool).await {
            Ok(true) => "/login",
            Ok(false) => "/setup",
            Err(_) => "/login",
        };

        // For HTMX requests, trigger a full-page redirect via HX-Redirect.
        if parts.headers.contains_key("hx-request") {
            let mut resp = axum::http::StatusCode::UNAUTHORIZED.into_response();
            if let Ok(val) = HeaderValue::from_str(target) {
                resp.headers_mut().insert("hx-redirect", val);
            }
            return Err(resp);
        }

        Err(Redirect::to(target).into_response())
    }
}
