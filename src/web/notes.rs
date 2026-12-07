use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::header::{ACCEPT, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::markdown::render_safe_markdown;
use crate::domain::note::{
    assign_note_project, convert_note_to_task, create_note_with_color, delete_note,
    export_note_markdown, get_note_detail, link_task_note, list_notes, reorder_notes,
    set_note_color, toggle_archive_note, toggle_pin_note, unlink_task_note, update_note, NoteCard,
    NoteDetail, NoteFilter, NoteSaveInput,
};
use crate::domain::project::{list_projects, Project};
use crate::domain::tag::{list_tags, Tag};
use crate::domain::task::{list_tasks, TaskFilter, TaskListItem, TaskSort, TaskView};
use crate::domain::time::today_str_in_tz;
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "notes/index.html")]
struct NotesIndexTemplate {
    active_nav: &'static str,
    page_title: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    notes: Vec<NoteCard>,
    tags: Vec<Tag>,
    show_archived: bool,
    show_unassigned: bool,
    filter_project_id: String,
    filter_tag: String,
    filter_query: String,
}

#[derive(Template)]
#[template(path = "notes/editor.html")]
struct NoteEditorTemplate {
    active_nav: &'static str,
    page_title: String,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    note: NoteDetail,
    available_tasks: Vec<TaskListItem>,
}

#[derive(Template)]
#[template(path = "notes/preview_partial.html")]
struct NotePreviewPartialTemplate {
    content_html: String,
    saved_at: String,
}

#[derive(Deserialize, Default)]
pub struct NotesQuery {
    pub archived: Option<String>,
    pub unassigned: Option<String>,
    pub project_id: Option<String>,
    pub tag: Option<String>,
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateNoteForm {
    pub csrf_token: Option<String>,
    pub title: String,
    #[serde(default)]
    pub content_md: String,
    pub project_id: Option<String>,
    #[serde(default)]
    pub tags_csv: String,
    pub color: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct ReorderNotesPayload {
    pub note_ids: Vec<i64>,
}

#[derive(Deserialize)]
pub struct NoteColorForm {
    pub csrf_token: Option<String>,
    pub color: String,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct AssignNoteProjectForm {
    pub csrf_token: Option<String>,
    pub project_id: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveNoteForm {
    pub csrf_token: Option<String>,
    pub title: String,
    #[serde(default)]
    pub content_md: String,
    pub project_id: Option<String>,
    #[serde(default)]
    pub tags_csv: String,
}

#[derive(Deserialize)]
pub struct CsrfOnlyForm {
    pub csrf_token: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct LinkTaskForm {
    pub csrf_token: Option<String>,
    pub task_id: i64,
}

pub async fn notes_index(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<NotesQuery>,
) -> Result<Response, AppError> {
    let show_archived = query
        .archived
        .as_deref()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let show_unassigned = query
        .unassigned
        .as_deref()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let filter_project = query
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());

    let filter = NoteFilter {
        archived: show_archived,
        unassigned_only: show_unassigned,
        project_id: filter_project,
        tag: query.tag.clone(),
        query: query.q.clone(),
    };

    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let notes = list_notes(&state.pool, user.id, &filter).await?;
    let tags = list_tags(&state.pool, user.id).await?;

    Ok(HtmlTemplate(NotesIndexTemplate {
        active_nav: "notes",
        page_title: if show_archived {
            "Archived Notes"
        } else if show_unassigned {
            "Quick Notes (Unassigned)"
        } else {
            "Notes"
        },
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        notes,
        tags,
        show_archived,
        show_unassigned,
        filter_project_id: query.project_id.unwrap_or_default(),
        filter_tag: query.tag.unwrap_or_default(),
        filter_query: query.q.unwrap_or_default(),
    })
    .into_response())
}

pub async fn note_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<CreateNoteForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let project_id = form
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());

    let note_id = create_note_with_color(
        &state.pool,
        user.id,
        NoteSaveInput {
            title: form.title,
            content_md: form.content_md,
            project_id,
            tags_csv: form.tags_csv,
        },
        form.color.as_deref(),
    )
    .await?;

    if let Some(ret) = form
        .return_to
        .as_deref()
        .map(str::trim)
        .filter(|p| p.starts_with('/') && !p.starts_with("//"))
    {
        return Ok(Redirect::to(ret).into_response());
    }

    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_assign_project(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<AssignNoteProjectForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let project_id = form
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());

    assign_note_project(&state.pool, user.id, note_id, project_id).await?;

    let wants_json = headers
        .get(ACCEPT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.contains("application/json"))
        .unwrap_or(false);
    if wants_json {
        return Ok((
            StatusCode::OK,
            Json(json!({ "ok": true, "note_id": note_id, "project_id": project_id })),
        )
            .into_response());
    }

    let target = match form.return_to.as_deref().map(str::trim) {
        Some(p) if p.starts_with('/') && !p.starts_with("//") => p,
        _ => "/notes",
    };
    Ok(Redirect::to(target).into_response())
}

pub async fn notes_reorder(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(payload): Json<ReorderNotesPayload>,
) -> Result<Response, AppError> {
    verify_csrf(&user.csrf_token, extract_header_csrf(&headers))?;
    reorder_notes(&state.pool, user.id, &payload.note_ids).await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))).into_response())
}

pub async fn note_set_color(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<NoteColorForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;
    set_note_color(&state.pool, user.id, note_id, &form.color).await?;

    let target = match form.return_to.as_deref().map(str::trim) {
        Some(p) if p.starts_with('/') && !p.starts_with("//") => p,
        _ => "/",
    };
    Ok(Redirect::to(target).into_response())
}

pub async fn note_editor(
    State(state): State<AppState>,
    user: AuthUser,
    Path(note_id): Path<i64>,
) -> Result<Response, AppError> {
    let Some(note) = get_note_detail(&state.pool, user.id, note_id).await? else {
        return Err(AppError::NotFound);
    };
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let today = today_str_in_tz(&user.timezone);
    let available_tasks = list_tasks(
        &state.pool,
        user.id,
        TaskView::All,
        &today,
        TaskSort::Created,
        &TaskFilter::default(),
    )
    .await?;

    Ok(HtmlTemplate(NoteEditorTemplate {
        active_nav: "notes",
        page_title: note.title.clone(),
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        note,
        available_tasks,
    })
    .into_response())
}

pub async fn note_save(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<SaveNoteForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let project_id = form
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());

    let content_html = render_safe_markdown(&form.content_md);
    let saved_at = update_note(
        &state.pool,
        user.id,
        note_id,
        NoteSaveInput {
            title: form.title,
            content_md: form.content_md,
            project_id,
            tags_csv: form.tags_csv,
        },
    )
    .await?;

    if headers.contains_key("hx-request") {
        return Ok(HtmlTemplate(NotePreviewPartialTemplate {
            content_html,
            saved_at,
        })
        .into_response());
    }

    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_toggle_pin(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    toggle_pin_note(&state.pool, user.id, note_id).await?;
    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_toggle_archive(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    toggle_archive_note(&state.pool, user.id, note_id).await?;
    Ok(Redirect::to("/notes").into_response())
}

pub async fn note_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_note(&state.pool, user.id, note_id).await?;
    Ok(Redirect::to("/notes").into_response())
}

pub async fn note_convert_to_task(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let _task_id = convert_note_to_task(&state.pool, user.id, note_id).await?;
    if let Some(ret) = form
        .return_to
        .as_deref()
        .map(str::trim)
        .filter(|p| p.starts_with('/') && !p.starts_with("//"))
    {
        return Ok(Redirect::to(ret).into_response());
    }
    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_link_task(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(note_id): Path<i64>,
    Form(form): Form<LinkTaskForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    link_task_note(&state.pool, user.id, form.task_id, note_id).await?;
    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_unlink_task(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path((note_id, task_id)): Path<(i64, i64)>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    unlink_task_note(&state.pool, user.id, task_id, note_id).await?;
    Ok(Redirect::to(&format!("/notes/{note_id}")).into_response())
}

pub async fn note_export_md(
    State(state): State<AppState>,
    user: AuthUser,
    Path(note_id): Path<i64>,
) -> Result<Response, AppError> {
    let Some(note) = get_note_detail(&state.pool, user.id, note_id).await? else {
        return Err(AppError::NotFound);
    };

    let (filename, markdown) = export_note_markdown(&note);
    let mut resp = (StatusCode::OK, markdown).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/markdown; charset=utf-8"),
    );
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(val) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(CONTENT_DISPOSITION, val);
    }
    Ok(resp)
}
