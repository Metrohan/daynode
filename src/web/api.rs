use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::AppState;
use crate::auth::ApiUser;
use crate::domain::calendar::{
    build_month_calendar, create_calendar_event, delete_calendar_event, update_calendar_event,
    UpdateCalendarEventInput,
};
use crate::domain::note::{
    assign_note_project, create_note, delete_note, get_note_detail, link_task_note, list_notes,
    set_note_color, toggle_archive_note, toggle_pin_note, unlink_task_note, update_note,
    NoteFilter, NoteSaveInput,
};
use crate::domain::project::{
    create_project, delete_project, get_project, list_projects, set_project_priority,
    toggle_archive_project, update_project, ProjectInput,
};
use crate::domain::search::search_workspace;
use crate::domain::task::{
    add_subtask, create_task, delete_subtask, delete_task, get_task_detail, list_tasks,
    toggle_subtask, toggle_task_complete, update_task, CreateTaskInput, TaskFilter, TaskSort,
    TaskView, UpdateTaskInput,
};
use crate::domain::time::{today_in_tz, today_str_in_tz};
use crate::domain::timeline::{
    create_timeline_block, delete_timeline_block, get_week_timeline, update_timeline_block,
    CreateTimelineBlockInput, UpdateTimelineBlockInput,
};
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

#[derive(Deserialize, Default)]
pub struct ApiPatchProject {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub priority: Option<i64>,
    pub is_archived: Option<bool>,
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
pub struct ApiPatchTask {
    pub title: Option<String>,
    pub description_md: Option<String>,
    pub project_id: Option<i64>,
    pub unassign_project: Option<bool>,
    pub priority: Option<i64>,
    pub due_date: Option<String>,
    pub clear_due_date: Option<bool>,
    pub due_time: Option<String>,
    pub clear_due_time: Option<bool>,
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct ApiCreateSubtask {
    pub title: String,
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

#[derive(Deserialize, Default)]
pub struct ApiPatchNote {
    pub title: Option<String>,
    pub content_md: Option<String>,
    pub project_id: Option<i64>,
    pub unassign_project: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub is_pinned: Option<bool>,
    pub is_archived: Option<bool>,
    pub color: Option<String>,
}

#[derive(Deserialize)]
pub struct ApiLinkTaskNote {
    pub task_id: i64,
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
pub struct ApiPatchTimelineBlock {
    pub project_id: Option<i64>,
    pub block_date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub clear_times: Option<bool>,
    pub title: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ApiCalendarQuery {
    pub month: Option<String>,
}

#[derive(Deserialize)]
pub struct ApiCreateCalendarEvent {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub event_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ApiPatchCalendarEvent {
    pub title: Option<String>,
    pub description: Option<String>,
    pub event_date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub clear_times: Option<bool>,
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

// ---------- Projects ----------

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
    let Some(existing) = get_project(&state.pool, user.id, project_id).await? else {
        return Err(ApiJsonError(AppError::NotFound));
    };

    let only_priority = body.name.is_none()
        && body.description.is_none()
        && body.color.is_none()
        && body.icon.is_none()
        && body.is_archived.is_none();

    if only_priority {
        if let Some(prio) = body.priority {
            set_project_priority(&state.pool, user.id, project_id, prio).await?;
        }
        return Ok((StatusCode::OK, Json(json!({ "ok": true, "id": project_id }))).into_response());
    }

    let has_meta = body.name.is_some()
        || body.description.is_some()
        || body.color.is_some()
        || body.icon.is_some()
        || body.priority.is_some();

    if has_meta {
        update_project(
            &state.pool,
            user.id,
            project_id,
            ProjectInput {
                name: body.name.unwrap_or(existing.name),
                description: body.description.unwrap_or(existing.description),
                color: body.color.unwrap_or(existing.color),
                icon: body.icon.unwrap_or(existing.icon),
                priority: body.priority.unwrap_or(existing.priority),
            },
        )
        .await?;
    }

    if let Some(want_archived) = body.is_archived {
        if want_archived != existing.is_archived {
            toggle_archive_project(&state.pool, user.id, project_id).await?;
        }
    }

    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": project_id }))).into_response())
}

pub async fn projects_delete(
    State(state): State<AppState>,
    user: ApiUser,
    Path(project_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    delete_project(&state.pool, user.id, project_id).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": project_id }))).into_response())
}

// ---------- Tasks & Subtasks ----------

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

pub async fn tasks_get(
    State(state): State<AppState>,
    user: ApiUser,
    Path(task_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    let Some(t) = get_task_detail(&state.pool, user.id, task_id).await? else {
        return Err(ApiJsonError(AppError::NotFound));
    };

    let tags: Vec<String> = t
        .tags_csv
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let subtasks: Vec<_> = t
        .subtasks
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "task_id": s.task_id,
                "title": s.title,
                "is_completed": s.is_completed
            })
        })
        .collect();
    let linked_notes: Vec<_> = t
        .linked_notes
        .into_iter()
        .map(|n| json!({ "id": n.id, "title": n.title }))
        .collect();

    Ok((
        StatusCode::OK,
        Json(json!({
            "id": t.id,
            "project_id": t.project_id,
            "title": t.title,
            "description_md": t.description_md,
            "priority": t.priority,
            "due_date": t.due_date,
            "due_time": t.due_time,
            "is_completed": t.is_completed,
            "completed_at": t.completed_at,
            "tags": tags,
            "subtasks": subtasks,
            "linked_notes": linked_notes,
            "created_at": t.created_at,
            "updated_at": t.updated_at
        })),
    )
        .into_response())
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

pub async fn tasks_patch(
    State(state): State<AppState>,
    user: ApiUser,
    Path(task_id): Path<i64>,
    Json(body): Json<ApiPatchTask>,
) -> Result<Response, ApiJsonError> {
    let Some(existing) = get_task_detail(&state.pool, user.id, task_id).await? else {
        return Err(ApiJsonError(AppError::NotFound));
    };

    let project_id = if body.unassign_project.unwrap_or(false) {
        None
    } else {
        body.project_id.or(existing.project_id)
    };

    let due_date = if body.clear_due_date.unwrap_or(false) {
        None
    } else {
        body.due_date.or(existing.due_date)
    };

    let due_time = if body.clear_due_time.unwrap_or(false) || body.clear_due_date.unwrap_or(false) {
        None
    } else {
        body.due_time.or(existing.due_time)
    };

    let tags_csv = body.tags.map(|t| t.join(","));

    update_task(
        &state.pool,
        user.id,
        task_id,
        UpdateTaskInput {
            title: body.title.unwrap_or(existing.title),
            description_md: body.description_md.unwrap_or(existing.description_md),
            project_id,
            priority: body.priority.unwrap_or(existing.priority),
            due_date,
            due_time,
            tags_csv,
            recurrence: None,
        },
    )
    .await?;

    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": task_id }))).into_response())
}

pub async fn tasks_delete(
    State(state): State<AppState>,
    user: ApiUser,
    Path(task_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    delete_task(&state.pool, user.id, task_id).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": task_id }))).into_response())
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

pub async fn subtasks_create(
    State(state): State<AppState>,
    user: ApiUser,
    Path(task_id): Path<i64>,
    Json(body): Json<ApiCreateSubtask>,
) -> Result<Response, ApiJsonError> {
    let id = add_subtask(&state.pool, user.id, task_id, &body.title).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "task_id": task_id })),
    )
        .into_response())
}

pub async fn subtasks_toggle(
    State(state): State<AppState>,
    user: ApiUser,
    Path(subtask_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    let task_id = toggle_subtask(&state.pool, user.id, subtask_id).await?;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "id": subtask_id, "task_id": task_id })),
    )
        .into_response())
}

pub async fn subtasks_delete(
    State(state): State<AppState>,
    user: ApiUser,
    Path(subtask_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    let task_id = delete_subtask(&state.pool, user.id, subtask_id).await?;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "id": subtask_id, "task_id": task_id })),
    )
        .into_response())
}

// ---------- Notes ----------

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

pub async fn notes_get(
    State(state): State<AppState>,
    user: ApiUser,
    Path(note_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    let Some(n) = get_note_detail(&state.pool, user.id, note_id).await? else {
        return Err(ApiJsonError(AppError::NotFound));
    };

    let linked_tasks: Vec<_> = n
        .linked_tasks
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "is_completed": t.is_completed
            })
        })
        .collect();

    Ok((
        StatusCode::OK,
        Json(json!({
            "id": n.id,
            "project_id": n.project_id,
            "title": n.title,
            "content_md": n.content_md,
            "is_pinned": n.is_pinned,
            "is_archived": n.is_archived,
            "tags": n.tags,
            "linked_tasks": linked_tasks,
            "created_at": n.created_at,
            "updated_at": n.updated_at
        })),
    )
        .into_response())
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

    let has_content_edit = body.title.is_some() || body.content_md.is_some() || body.tags.is_some();
    let has_project_edit = body.project_id.is_some() || body.unassign_project.unwrap_or(false);

    if has_content_edit {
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
    } else if has_project_edit {
        let target_proj = if body.unassign_project.unwrap_or(false) {
            None
        } else {
            body.project_id.or(existing.project_id)
        };
        assign_note_project(&state.pool, user.id, note_id, target_proj).await?;
    }

    if let Some(want_pinned) = body.is_pinned {
        if want_pinned != existing.is_pinned {
            toggle_pin_note(&state.pool, user.id, note_id).await?;
        }
    }

    if let Some(want_archived) = body.is_archived {
        if want_archived != existing.is_archived {
            toggle_archive_note(&state.pool, user.id, note_id).await?;
        }
    }

    if let Some(ref color) = body.color {
        set_note_color(&state.pool, user.id, note_id, color).await?;
    }

    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": note_id }))).into_response())
}

pub async fn notes_delete(
    State(state): State<AppState>,
    user: ApiUser,
    Path(note_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    delete_note(&state.pool, user.id, note_id).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": note_id }))).into_response())
}

pub async fn notes_link_task(
    State(state): State<AppState>,
    user: ApiUser,
    Path(note_id): Path<i64>,
    Json(body): Json<ApiLinkTaskNote>,
) -> Result<Response, ApiJsonError> {
    link_task_note(&state.pool, user.id, body.task_id, note_id).await?;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "note_id": note_id, "task_id": body.task_id })),
    )
        .into_response())
}

pub async fn notes_unlink_task(
    State(state): State<AppState>,
    user: ApiUser,
    Path((note_id, task_id)): Path<(i64, i64)>,
) -> Result<Response, ApiJsonError> {
    unlink_task_note(&state.pool, user.id, task_id, note_id).await?;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "note_id": note_id, "task_id": task_id })),
    )
        .into_response())
}

// ---------- Timeline ----------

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

pub async fn timeline_patch_block(
    State(state): State<AppState>,
    user: ApiUser,
    Path(block_id): Path<i64>,
    Json(body): Json<ApiPatchTimelineBlock>,
) -> Result<Response, ApiJsonError> {
    let updated = update_timeline_block(
        &state.pool,
        user.id,
        block_id,
        UpdateTimelineBlockInput {
            project_id: body.project_id,
            block_date: body.block_date,
            start_time: body.start_time,
            end_time: body.end_time,
            clear_times: body.clear_times.unwrap_or(false),
            title: body.title,
        },
    )
    .await?;

    Ok((
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "block": {
                "id": updated.id,
                "project_id": updated.project_id,
                "project_name": updated.project_name,
                "block_date": updated.block_date,
                "start_time": updated.start_time,
                "end_time": updated.end_time,
                "title": updated.title
            }
        })),
    )
        .into_response())
}

pub async fn timeline_delete_block(
    State(state): State<AppState>,
    user: ApiUser,
    Path(block_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    delete_timeline_block(&state.pool, user.id, block_id).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": block_id }))).into_response())
}

// ---------- Calendar ----------

pub async fn calendar_get(
    State(state): State<AppState>,
    user: ApiUser,
    Query(query): Query<ApiCalendarQuery>,
) -> Result<Response, ApiJsonError> {
    let today = today_in_tz(&user.timezone);
    let (year, month) = match query.month.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => {
            let parts: Vec<&str> = s.split('-').collect();
            if parts.len() != 2 {
                return Err(ApiJsonError(AppError::BadRequest(
                    "Month must be formatted as YYYY-MM.".to_string(),
                )));
            }
            let y: i32 = parts[0].parse().map_err(|_| {
                ApiJsonError(AppError::BadRequest(
                    "Invalid year in month parameter.".to_string(),
                ))
            })?;
            let m: u32 = parts[1].parse().map_err(|_| {
                ApiJsonError(AppError::BadRequest(
                    "Invalid month in month parameter.".to_string(),
                ))
            })?;
            (y, m)
        }
        _ => (today.year(), today.month()),
    };

    let cal = build_month_calendar(&state.pool, user.id, year, month, today).await?;
    let days: Vec<_> = cal
        .cells
        .into_iter()
        .filter(|c| c.in_month)
        .map(|c| {
            let items: Vec<_> = c
                .items
                .into_iter()
                .map(|it| {
                    json!({
                        "kind": it.kind,
                        "id": it.id,
                        "title": it.title,
                        "time_label": it.time_label,
                        "color": it.color,
                        "source": it.source
                    })
                })
                .collect();
            json!({
                "date": c.date_str,
                "is_today": c.is_today,
                "items": items
            })
        })
        .collect();

    Ok((
        StatusCode::OK,
        Json(json!({
            "year": cal.year,
            "month": cal.month,
            "month_label": cal.month_label,
            "days": days
        })),
    )
        .into_response())
}

pub async fn calendar_create_event(
    State(state): State<AppState>,
    user: ApiUser,
    Json(body): Json<ApiCreateCalendarEvent>,
) -> Result<Response, ApiJsonError> {
    let id = create_calendar_event(
        &state.pool,
        user.id,
        &body.title,
        &body.description,
        &body.event_date,
        body.start_time.as_deref(),
        body.end_time.as_deref(),
        "local",
        None,
        None,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

pub async fn calendar_patch_event(
    State(state): State<AppState>,
    user: ApiUser,
    Path(event_id): Path<i64>,
    Json(body): Json<ApiPatchCalendarEvent>,
) -> Result<Response, ApiJsonError> {
    update_calendar_event(
        &state.pool,
        user.id,
        event_id,
        UpdateCalendarEventInput {
            title: body.title,
            description: body.description,
            event_date: body.event_date,
            start_time: body.start_time,
            end_time: body.end_time,
            clear_times: body.clear_times.unwrap_or(false),
        },
    )
    .await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": event_id }))).into_response())
}

pub async fn calendar_delete_event(
    State(state): State<AppState>,
    user: ApiUser,
    Path(event_id): Path<i64>,
) -> Result<Response, ApiJsonError> {
    delete_calendar_event(&state.pool, user.id, event_id).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true, "id": event_id }))).into_response())
}

// ---------- Search ----------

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
