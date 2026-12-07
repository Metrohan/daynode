use askama::Template;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::AuthUser;
use crate::domain::note::{list_notes, NoteCard, NoteFilter};
use crate::domain::project::{list_projects, Project};
use crate::domain::task::{list_tasks, TaskFilter, TaskListItem, TaskSort, TaskView};
use crate::domain::time::today_str_in_tz;
use crate::domain::timeline::{list_day_blocks, TimelineBlock};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "home/index.html")]
struct HomeTemplate {
    active_nav: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    quick_notes: Vec<NoteCard>,
    recent_notes: Vec<NoteCard>,
    today_tasks: Vec<TaskListItem>,
    today_blocks: Vec<TimelineBlock>,
    today_date: String,
    prefill_title: String,
    prefill_body: String,
}

#[derive(Deserialize, Default)]
pub struct HomeQuery {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
}

pub async fn home_page(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<HomeQuery>,
) -> Result<Response, AppError> {
    render_home(&state, user, query).await
}

/// PWA Web Share Target handler (`GET /share?title=...&text=...&url=...`).
/// Pre-fills the CSRF-protected Quick Post-it composer on Home without mutating state on GET.
pub async fn share_target(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<HomeQuery>,
) -> Result<Response, AppError> {
    render_home(&state, user, query).await
}

async fn render_home(
    state: &AppState,
    user: AuthUser,
    query: HomeQuery,
) -> Result<Response, AppError> {
    let today_date = today_str_in_tz(&user.timezone);
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;

    let all_active_notes = list_notes(
        &state.pool,
        user.id,
        &NoteFilter {
            archived: false,
            ..Default::default()
        },
    )
    .await?;

    let quick_notes: Vec<NoteCard> = all_active_notes
        .iter()
        .filter(|n| n.project_id.is_none())
        .take(6)
        .cloned()
        .collect();

    let recent_notes: Vec<NoteCard> = all_active_notes.into_iter().take(12).collect();

    let today_tasks: Vec<TaskListItem> = list_tasks(
        &state.pool,
        user.id,
        TaskView::Today,
        &today_date,
        TaskSort::Priority,
        &TaskFilter::default(),
    )
    .await?
    .into_iter()
    .take(8)
    .collect();

    let today_blocks = list_day_blocks(&state.pool, user.id, &today_date).await?;

    let prefill_title = query.title.unwrap_or_default().trim().to_string();
    let mut body_parts = Vec::new();
    if let Some(t) = query
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body_parts.push(t.to_string());
    }
    if let Some(u) = query
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        body_parts.push(u.to_string());
    }
    let prefill_body = body_parts.join("\n");

    Ok(HtmlTemplate(HomeTemplate {
        active_nav: "home",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        quick_notes,
        recent_notes,
        today_tasks,
        today_blocks,
        today_date,
        prefill_title,
        prefill_body,
    })
    .into_response())
}
