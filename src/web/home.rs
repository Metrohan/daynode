use askama::Template;
use axum::extract::State;
use axum::response::{IntoResponse, Response};

use crate::app::AppState;
use crate::auth::AuthUser;
use crate::domain::note::{list_notes, NoteCard, NoteFilter};
use crate::domain::project::{list_projects, Project};
use crate::domain::task::{list_tasks, TaskFilter, TaskListItem, TaskSort, TaskView};
use crate::domain::time::today_str_in_tz;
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
    today_date: String,
}

pub async fn home_page(
    State(state): State<AppState>,
    user: AuthUser,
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
        today_date,
    })
    .into_response())
}
