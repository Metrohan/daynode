use askama::Template;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Utc;
use serde::Deserialize;
use sqlx::Row;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::password::{hash_password, verify_password};
use crate::auth::session::{
    attach_cookie, clear_session_cookie_header, create_session, delete_session, has_any_user,
    session_cookie_header, AuthUser,
};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "auth/setup.html")]
struct SetupTemplate {
    error: Option<String>,
    username: String,
}

#[derive(Template)]
#[template(path = "auth/login.html")]
struct LoginTemplate {
    error: Option<String>,
    username: String,
}

#[derive(Deserialize)]
pub struct SetupForm {
    pub username: String,
    pub password: String,
    pub password_confirm: String,
}

#[derive(Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct LogoutForm {
    pub csrf_token: Option<String>,
}

pub async fn setup_page(State(state): State<AppState>) -> Result<Response, AppError> {
    if has_any_user(&state.pool).await? {
        return Ok(Redirect::to("/login").into_response());
    }
    Ok(HtmlTemplate(SetupTemplate {
        error: None,
        username: String::new(),
    })
    .into_response())
}

pub async fn setup_submit(
    State(state): State<AppState>,
    Form(form): Form<SetupForm>,
) -> Result<Response, AppError> {
    if has_any_user(&state.pool).await? {
        return Ok(Redirect::to("/login").into_response());
    }

    let username = form.username.trim().to_string();
    if let Err(msg) = validate_setup_input(&username, &form.password, &form.password_confirm) {
        return Ok((
            StatusCode::BAD_REQUEST,
            HtmlTemplate(SetupTemplate {
                error: Some(msg),
                username,
            }),
        )
            .into_response());
    }

    let password_hash = hash_password(form.password).await?;
    let now = Utc::now().to_rfc3339();

    let mut tx = state.pool.begin().await?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *tx)
        .await?;
    if existing > 0 {
        tx.rollback().await?;
        return Ok(Redirect::to("/login").into_response());
    }

    let result = sqlx::query(
        "INSERT INTO users (username, password_hash, timezone, theme, created_at, updated_at)
         VALUES (?, ?, ?, 'system', ?, ?)",
    )
    .bind(&username)
    .bind(&password_hash)
    .bind(&state.config.default_timezone)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    let user_id = result.last_insert_rowid();
    tx.commit().await?;

    let (raw_token, _csrf) =
        create_session(&state.pool, user_id, state.config.session_days).await?;
    let cookie = session_cookie_header(
        &raw_token,
        state.config.session_days,
        state.config.cookie_secure,
    )?;

    Ok(attach_cookie(
        Redirect::to("/today").into_response(),
        cookie,
    ))
}

pub async fn login_page(State(state): State<AppState>) -> Result<Response, AppError> {
    if !has_any_user(&state.pool).await? {
        return Ok(Redirect::to("/setup").into_response());
    }
    Ok(HtmlTemplate(LoginTemplate {
        error: None,
        username: String::new(),
    })
    .into_response())
}

pub async fn login_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Result<Response, AppError> {
    if !has_any_user(&state.pool).await? {
        return Ok(Redirect::to("/setup").into_response());
    }

    let username = form.username.trim().to_string();
    let rate_key = rate_limit_key(&headers, &username);

    if state.rate_limiter.is_limited(&rate_key) {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            HtmlTemplate(LoginTemplate {
                error: Some("Too many failed login attempts. Please try again later.".to_string()),
                username,
            }),
        )
            .into_response());
    }

    let row = sqlx::query("SELECT id, password_hash FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(&state.pool)
        .await?;

    let authenticated_user_id = match row {
        Some(row) => {
            let user_id: i64 = row.try_get("id")?;
            let hash: String = row.try_get("password_hash")?;
            if verify_password(form.password, hash).await? {
                Some(user_id)
            } else {
                None
            }
        }
        None => None,
    };

    let Some(user_id) = authenticated_user_id else {
        state.rate_limiter.record_failure(&rate_key);
        return Ok((
            StatusCode::UNAUTHORIZED,
            HtmlTemplate(LoginTemplate {
                error: Some("Invalid username or password.".to_string()),
                username,
            }),
        )
            .into_response());
    };

    state.rate_limiter.clear(&rate_key);

    let (raw_token, _csrf) =
        create_session(&state.pool, user_id, state.config.session_days).await?;
    let cookie = session_cookie_header(
        &raw_token,
        state.config.session_days,
        state.config.cookie_secure,
    )?;

    Ok(attach_cookie(
        Redirect::to("/today").into_response(),
        cookie,
    ))
}

pub async fn logout_submit(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<LogoutForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_session(&state.pool, &user.session_id).await?;
    let clear_cookie = clear_session_cookie_header(state.config.cookie_secure)?;

    Ok(attach_cookie(
        Redirect::to("/login").into_response(),
        clear_cookie,
    ))
}

fn validate_setup_input(username: &str, password: &str, confirm: &str) -> Result<(), String> {
    if username.len() < 3 || username.len() > 32 {
        return Err("Username must be between 3 and 32 characters.".to_string());
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(
            "Username may only contain letters, numbers, underscores, and hyphens.".to_string(),
        );
    }
    if password.len() < 10 {
        return Err("Password must be at least 10 characters long.".to_string());
    }
    if password != confirm {
        return Err("Passwords do not match.".to_string());
    }
    Ok(())
}

fn rate_limit_key(headers: &HeaderMap, username: &str) -> String {
    let forwarded = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local");
    format!("{forwarded}:{}", username.to_ascii_lowercase())
}
