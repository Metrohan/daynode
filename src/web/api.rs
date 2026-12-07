use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::AppState;
use crate::auth::ApiUser;
use crate::domain::note::{
    assign_note_project, create_note, get_note_detail, list_notes, update_note, NoteFilter,
    NoteSaveInput,
};
use crate::domain::project::{create_project, list_projects, set_project_priority, ProjectInput};
use crate::domain::search::search_workspace;
use crate::domain::task::{
    create_task, list_tasks, toggle_task_complete, CreateTaskInput, TaskFilter, TaskSort, TaskView,
};
use crate::domain::time::{today_in_tz, today_str_in_tz};
use crate::domain::timeline::{create_timeline_block, get_week_timeline, CreateTimelineBlockInput};
use crate::error::AppError;

#[derive(Serialize)]
struct ApiProject {
    id: i64,
    name: String,
    description: String,
    color: String,
    priority: i64,
    priority_label: &'static str,
    is_archived: bool,
    open_task_count: i64,
    note_count: i64,
}

#[derive(Serialize)]
struct ApiTask {
    id: i64,
    project_id: Option<i64>,
    project_name: Option<String>,
    title: String,
    priority: i64,
    due_date: Option<String>,
    due_time: Option<String>,
    is_completed: bool,
    is_overdue: bool,
    is_recurring: bool,
}

#[derive(Serialize)]
struct ApiNote {
    id: i64,
    project_id: Option<i64>,
    project_name: Option<String>,
    title: String,
    excerpt: String,
    is_pinned: bool,
    is_archived: bool,
    tags: Vec<String>,
    updated_at: String,
}

#[derive(Deserialize)]
pub struct ApiCreateProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_priority")]
    pub priority: i64,
}

#[derive(Deserialize)]
pub struct ApiPatchProject {
    pub priority: i64,
}

#[derive(Deserialize, Default)]
pub struct ApiTasksQuery {
    pub view: Option<String>,
    pub project_id: Option<i64>,
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct ApiCreateTask {
    pub title: String,
    #[serde(default)]
    pub description_md: String,
    pub project_id: Option<i64>,
    #[serde(default)]
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ApiNotesQuery {
    pub project_id: Option<i64>,
    pub unassigned: Option<bool>,
    pub archived: Option<bool>,
    pub tag: Option<String>,
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct ApiCreateNote {
    pub title: String,
    #[serde(default)]
    pub content_md: String,
    pub project_id: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
pub struct ApiPatchNote {
    pub title: Option<String>,
    pub content_md: Option<String>,
    pub project_id: Option<i64>,
    pub unassign_project: Option<bool>,
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
pub struct ApiTimelineQuery {
    pub week: Option<String>,
}

#[derive(Deserialize)]
pub struct ApiCreateTimelineBlock {
    pub project_id: i64,
    pub block_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    #[serde(default)]
    pub title: String,
}

#[derive(Deserialize, Default)]
pub struct ApiSearchQuery {
    pub q: Option<String>,
}

fn default_color() -> String {
    "#2563eb".to_string()
}

fn default_icon() -> String {
    "folder".to_string()
}

fn default_priority() -> i64 {
    1
}

pub async fn me(user: ApiUser) -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "id": user.id,
            "username": user.username,
            "timezone": user.timezone,
            "token_id": user.token_id
        })),
    )
        .into_response()
}

pub async fn projects_list(
    State(state): State<AppState>,
    user: ApiUser,
) -> Result<Response, ApiJsonError> {
    let projects = list_projects(&state.pool, user.id, true).await?;
    let out: Vec<ApiProject> = projects
        .into_iter()
        .map(|p| {
            let priority_label = p.priority_label();
            ApiProject {
                id: p.id,
                name: p.name,
                description: p.description,
                color: p.color,
                priority: p.priority,
                priority_label,
                is_archived: p.is_archived,
                open_task_count: p.open_task_count,
                note_count: p.note_count,
            }
        })
        .collect();
    Ok((StatusCode::OK, Json(json!({ "projects": out }))).into_response())
}

pub async fn projects_create(
    State(state): State<AppState>,
    user: ApiUser,
    Json(body): Json<ApiCreateProject>,
) -> Result<Response, ApiJsonError> {
    let id = create_project(
        &state.pool,
        user.id,
        ProjectInput {
            name: body.name,
            description: body.description,
            color: body.color,
            icon: body.icon,
            priority: body.priority,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn projects_patch(
    State(state): State<AppState>,
    user: ApiUser,
    Path(project_id): Path<i64>,
    Json(body): Json<ApiPatchProject>,
) -> Result<Response, ApiJsonError> {
    set_project_priority(&state.pool, user.id, project_id, body.priority).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))).into_response())
}

pub async fn tasks_list(
    State(state): State<AppState>,
    user: ApiUser,
    Query(query): Query<ApiTasksQuery>,
) -> Result<Response, ApiJsonError> {
    let today = today_str_in_tz(&user.timezone);
    let view = if let Some(pid) = query.project_id {
        TaskView::Project(pid)
    } else {
        match query.view.as_deref() {
            Some("today") => TaskView::Today,
            Some("inbox") => TaskView::Inbox,
            Some("upcoming") => TaskView::Upcoming,
            Some("overdue") => TaskView::Overdue,
            Some("completed") => TaskView::Completed,
            _ => TaskView::All,
        }
    };

    let tasks = list_tasks(
        &state.pool,
        user.id,
        view,
        &today,
        TaskSort::DueDate,
        &TaskFilter {
            priority: None,
            query: query.q,
        },
    )
    .await?;

    let out: Vec<ApiTask> = tasks
        .into_iter()
        .map(|t| ApiTask {
            id: t.id,
            project_id: t.project_id,
            project_name: t.project_name,
            title: t.title,
            priority: t.priority,
            due_date: t.due_date,
            due_time: t.due_time,
            is_completed: t.is_completed,
            is_overdue: t.is_overdue,
            is_recurring: t.is_recurring,
        })
        .collect();
    Ok((StatusCode::OK, Json(json!({ "tasks": out }))).into_response())
}

pub async fn tasks_create(
    State(state): State<AppState>,
    user: ApiUser,
    Json(body): Json<ApiCreateTask>,
) -> Result<Response, ApiJsonError> {
    let id = create_task(
        &state.pool,
        user.id,
        CreateTaskInput {
            title: body.title,
            description_md: body.description_md,
            project_id: body.project_id,
            priority: body.priority,
            due_date: body.due_date,
            due_time: body.due_time,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn tasks_toggle(
    State(state): State<AppState>,
    user: ApiUser,
    Path(task_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    let is_completed = toggle_task_complete(&state.pool, user.id, task_id, &user.timezone).await?;
    Ok((
        StatusCode::OK,
        Json(json!({ "id": task_id, "is_completed": is_completed })),
    )
        .into_response())
}

pub async fn notes_list(
    State(state): State<AppState>,
    user: ApiUser,
    Query(query): Query<ApiNotesQuery>,
) -> Result<Response, ApiJsonError> {
    let notes = list_notes(
        &state.pool,
        user.id,
        &NoteFilter {
            archived: query.archived.unwrap_or(false),
            unassigned_only: query.unassigned.unwrap_or(false),
            project_id: query.project_id,
            tag: query.tag,
            query: query.q,
        },
    )
    .await?;

    let out: Vec<ApiNote> = notes
        .into_iter()
        .map(|n| ApiNote {
            id: n.id,
            project_id: n.project_id,
            project_name: n.project_name,
            title: n.title,
            excerpt: n.excerpt,
            is_pinned: n.is_pinned,
            is_archived: n.is_archived,
            tags: n.tags,
            updated_at: n.updated_at,
        })
        .collect();
    Ok((StatusCode::OK, Json(json!({ "notes": out }))).into_response())
}

pub async fn notes_create(
    State(state): State<AppState>,
    user: ApiUser,
    Json(body): Json<ApiCreateNote>,
) -> Result<Response, ApiJsonError> {
    let id = create_note(
        &state.pool,
        user.id,
        NoteSaveInput {
            title: body.title,
            content_md: body.content_md,
            project_id: body.project_id,
            tags_csv: body.tags.join(","),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn notes_patch(
    State(state): State<AppState>,
    user: ApiUser,
    Path(note_id): Path<i64>,
    Json(body): Json<ApiPatchNote>,
) -> Result<Response, ApiJsonError> {
    let Some(existing) = get_note_detail(&state.pool, user.id, note_id).await? else {
        return Err(ApiJsonError(AppError::NotFound));
    };

    if body.title.is_none() && body.content_md.is_none() && body.tags.is_none() {
        let target_proj = if body.unassign_project.unwrap_or(false) {
            None
        } else {
            body.project_id.or(existing.project_id)
        };
        assign_note_project(&state.pool, user.id, note_id, target_proj).await?;
        return Ok((StatusCode::OK, Json(json!({ "ok": true, "id": note_id }))).into_response());
    }

    let project_id = if body.unassign_project.unwrap_or(false) {
        None
    } else {
        body.project_id.or(existing.project_id)
    };
    let tags_csv = body.tags.map(|t| t.join(",")).unwrap_or(existing.tags_csv);

    update_note(
        &state.pool,
        user.id,
        note_id,
        NoteSaveInput {
            title: body.title.unwrap_or(existing.title),
            content_md: body.content_md.unwrap_or(existing.content_md),
            project_id,
            tags_csv,
        },
    )
    .await?;

    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": note_id }))).into_response())
}

pub async fn timeline_get(
    State(state): State<AppState>,
    user: ApiUser,
    Query(query): Query<ApiTimelineQuery>,
) -> Result<Response, ApiJsonError> {
    let today = today_in_tz(&user.timezone);
    let anchor = query
        .week
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
        .unwrap_or(today);

    let week = get_week_timeline(&state.pool, user.id, anchor, today).await?;
    let days: Vec<_> = week
        .days
        .into_iter()
        .map(|d| {
            let blocks: Vec<_> = d
                .blocks
                .into_iter()
                .map(|b| {
                    json!({
                        "id": b.id,
                        "project_id": b.project_id,
                        "project_name": b.project_name,
                        "block_date": b.block_date,
                        "start_time": b.start_time,
                        "end_time": b.end_time,
                        "title": b.title
                    })
                })
                .collect();
            json!({
                "date": d.date_str,
                "day": d.day_name,
                "blocks": blocks
            })
        })
        .collect();

    Ok((
        StatusCode::OK,
        Json(json!({
            "monday": week.monday_str,
            "sunday": week.sunday_str,
            "days": days
        })),
    )
        .into_response())
}

pub async fn timeline_create_block(
    State(state): State<AppState>,
    user: ApiUser,
    Json(body): Json<ApiCreateTimelineBlock>,
) -> Result<Response, ApiJsonError> {
    let id = create_timeline_block(
        &state.pool,
        user.id,
        CreateTimelineBlockInput {
            project_id: body.project_id,
            block_date: body.block_date,
            start_time: body.start_time,
            end_time: body.end_time,
            title: body.title,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn search(
    State(state): State<AppState>,
    user: ApiUser,
    Query(query): Query<ApiSearchQuery>,
) -> Result<Response, ApiJsonError> {
    let q = query.q.unwrap_or_default();
    let res = search_workspace(&state.pool, user.id, &q).await?;

    let tasks: Vec<_> = res
        .tasks
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "due_date": t.due_date,
                "is_completed": t.is_completed
            })
        })
        .collect();
    let notes: Vec<_> = res
        .notes
        .into_iter()
        .map(|n| {
            json!({
                "id": n.id,
                "title": n.title,
                "updated_at": n.updated_at,
                "is_archived": n.is_archived
            })
        })
        .collect();

    Ok((
        StatusCode::OK,
        Json(json!({ "query": q, "tasks": tasks, "notes": notes })),
    )
        .into_response())
}

/// JSON error adapter for `/api/v1` endpoints.
pub struct ApiJsonError(AppError);

impl From<AppError> for ApiJsonError {
    fn from(value: AppError) -> Self {
        Self(value)
    }
}

impl IntoResponse for ApiJsonError {
    fn into_response(self) -> Response {
        let (status, msg) = match &self.0 {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m.clone()),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "Unauthorized".to_string()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, m.clone()),
            AppError::NotFound => (StatusCode::NOT_FOUND, "Not found".to_string()),
            AppError::TooManyRequests => (
                StatusCode::TOO_MANY_REQUESTS,
                "Too many requests".to_string(),
            ),
            _ => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error".to_string(),
            ),
        };
        (status, Json(json!({ "error": msg }))).into_response()
    }
}
