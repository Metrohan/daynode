pub mod assets;
pub mod templates;

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde_json::json;

use crate::app::AppState;
use crate::auth::AuthUser;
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
}

pub async fn root_redirect(_user: AuthUser) -> Redirect {
    Redirect::to("/today")
}

pub async fn today_view(user: AuthUser) -> Response {
    render_view(
        user,
        "today",
        "Today",
        "Nothing scheduled for today",
        "Tasks due today will appear here. Quick task creation arrives in Phase 2.",
    )
}

pub async fn inbox_view(user: AuthUser) -> Response {
    render_view(
        user,
        "inbox",
        "Inbox",
        "Your inbox is clear",
        "Uncategorized tasks automatically land here for quick triage.",
    )
}

pub async fn upcoming_view(user: AuthUser) -> Response {
    render_view(
        user,
        "upcoming",
        "Upcoming",
        "No upcoming tasks",
        "Tasks with future due dates will be grouped here.",
    )
}

pub async fn overdue_view(user: AuthUser) -> Response {
    render_view(
        user,
        "overdue",
        "Overdue",
        "No overdue tasks",
        "You are caught up on all scheduled deadlines.",
    )
}

pub async fn all_tasks_view(user: AuthUser) -> Response {
    render_view(
        user,
        "all",
        "All Tasks",
        "No active tasks yet",
        "Create your first task to start organizing your workspace.",
    )
}

pub async fn completed_view(user: AuthUser) -> Response {
    render_view(
        user,
        "completed",
        "Completed",
        "No completed tasks yet",
        "Finished tasks are kept here so you can review your history.",
    )
}

pub async fn notes_view(user: AuthUser) -> Response {
    render_view(
        user,
        "notes",
        "Notes",
        "No notes yet",
        "Markdown notes with autosave, checklists, and full-text search arrive in Phase 3.",
    )
}

pub async fn projects_view(user: AuthUser) -> Response {
    render_view(
        user,
        "projects",
        "Projects",
        "No projects yet",
        "Create custom projects (Academic, Work, Homelab, Personal) to organize tasks and notes.",
    )
}

pub async fn settings_view(user: AuthUser) -> Response {
    render_view(
        user,
        "settings",
        "Settings",
        "Workspace Settings",
        "Timezone, theme, backup, and export controls will live here.",
    )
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

fn render_view(
    user: AuthUser,
    active_nav: &'static str,
    page_title: &'static str,
    empty_heading: &'static str,
    empty_hint: &'static str,
) -> Response {
    HtmlTemplate(WorkspaceViewTemplate {
        active_nav,
        page_title,
        empty_heading,
        empty_hint,
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
    })
    .into_response()
}
