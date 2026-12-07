use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::project::{
    create_project, delete_project, list_projects, toggle_archive_project, update_project, Project,
    ProjectInput,
};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "projects/index.html")]
struct ProjectsIndexTemplate {
    active_nav: &'static str,
    page_title: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
pub struct ProjectForm {
    pub csrf_token: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Deserialize)]
pub struct CsrfOnlyForm {
    pub csrf_token: Option<String>,
}

pub async fn projects_index(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let all_projects = list_projects(&state.pool, user.id, true).await?;
    let sidebar_projects = all_projects
        .iter()
        .filter(|p| !p.is_archived)
        .cloned()
        .collect();

    Ok(HtmlTemplate(ProjectsIndexTemplate {
        active_nav: "projects",
        page_title: "Projects",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        projects: all_projects,
    })
    .into_response())
}

pub async fn project_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<ProjectForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    create_project(
        &state.pool,
        user.id,
        ProjectInput {
            name: form.name,
            description: form.description,
            color: form.color,
            icon: form.icon,
        },
    )
    .await?;

    Ok(Redirect::to("/projects").into_response())
}

pub async fn project_update(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
    Form(form): Form<ProjectForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    update_project(
        &state.pool,
        user.id,
        project_id,
        ProjectInput {
            name: form.name,
            description: form.description,
            color: form.color,
            icon: form.icon,
        },
    )
    .await?;

    Ok(Redirect::to("/projects").into_response())
}

pub async fn project_toggle_archive(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    toggle_archive_project(&state.pool, user.id, project_id).await?;
    Ok(Redirect::to("/projects").into_response())
}

pub async fn project_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(project_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_project(&state.pool, user.id, project_id).await?;
    Ok(Redirect::to("/projects").into_response())
}
