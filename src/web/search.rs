use askama::Template;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::AuthUser;
use crate::domain::project::{list_projects, Project};
use crate::domain::search::{search_workspace, NoteSearchHit, TaskSearchHit};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "search/index.html")]
struct SearchTemplate {
    active_nav: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    query: String,
    tasks: Vec<TaskSearchHit>,
    notes: Vec<NoteSearchHit>,
}

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn search_page(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<SearchQuery>,
) -> Result<Response, AppError> {
    let q = query.q.unwrap_or_default();
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let results = search_workspace(&state.pool, user.id, &q).await?;

    Ok(HtmlTemplate(SearchTemplate {
        active_nav: "search",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        query: q,
        tasks: results.tasks,
        notes: results.notes,
    })
    .into_response())
}
