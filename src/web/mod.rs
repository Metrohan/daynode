pub mod assets;
pub mod projects;
pub mod tasks;
pub mod templates;

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde_json::json;

use crate::app::AppState;
use crate::auth::AuthUser;
use crate::domain::project::{list_projects, Project};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "workspace/view.html")]
struct WorkspaceViewTemplate {
    active_nav: &'static str,
    page_title: &'static str,
    empty_heading: &'static str,
    empty_hint: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
}

pub async fn root_redirect(_user: AuthUser) -> Redirect {
    Redirect::to("/today")
}

pub async fn notes_view(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    Ok(HtmlTemplate(WorkspaceViewTemplate {
        active_nav: "notes",
        page_title: "Notes",
        empty_heading: "No notes yet",
        empty_hint:
            "Markdown notes with autosave, checklists, and full-text search arrive in Phase 3.",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
    })
    .into_response())
}

pub async fn settings_view(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    Ok(HtmlTemplate(WorkspaceViewTemplate {
        active_nav: "settings",
        page_title: "Settings",
        empty_heading: "Workspace Settings",
        empty_hint: "Timezone, theme, backup, and export controls arrive in Phase 4.",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
    })
    .into_response())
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
