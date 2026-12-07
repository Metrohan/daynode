pub mod assets;
pub mod notes;
pub mod projects;
pub mod search;
pub mod settings;
pub mod tasks;
pub mod templates;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use axum::Json;
use serde_json::json;

use crate::app::AppState;
use crate::auth::AuthUser;
use crate::error::AppError;

pub async fn root_redirect(_user: AuthUser) -> Redirect {
    Redirect::to("/today")
}

pub async fn healthz(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.pool)
        .await?;
    Ok((
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "service": "daynode"
        })),
    ))
}
