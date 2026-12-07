use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::note::{list_notes, NoteCard, NoteFilter};
use crate::domain::project::{get_project, list_projects, Project};
use crate::domain::recurrence::RecurrenceInput;
use crate::domain::task::{
    add_subtask, bulk_complete_tasks, bulk_delete_tasks, bulk_move_tasks, create_task,
    delete_subtask, delete_task, get_task_detail, get_task_item, list_tasks, toggle_subtask,
    toggle_task_complete, update_task, CreateTaskInput, TaskDetail, TaskFilter, TaskListItem,
    TaskSort, TaskView, UpdateTaskInput,
};
use crate::domain::time::today_str_in_tz;
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "tasks/list.html")]
struct TaskListTemplate {
    active_nav: String,
    page_title: String,
    view_path: String,
    empty_heading: String,
    empty_hint: String,
    default_project_id: Option<i64>,
    default_due_date: String,
    is_completed_view: bool,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    current_project: Option<Project>,
    project_notes: Vec<NoteCard>,
    tasks: Vec<TaskListItem>,
    sort: String,
    filter_priority: String,
    filter_query: String,
}

#[derive(Template)]
#[template(path = "tasks/item.html")]
struct TaskItemTemplate {
    task: TaskListItem,
    return_to: String,
}

#[derive(Template)]
#[template(path = "tasks/detail.html")]
struct TaskDetailTemplate {
    task: TaskDetail,
    projects: Vec<Project>,
    csrf_token: String,
    return_to: String,
}

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub sort: Option<String>,
    pub priority: Option<String>,
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateTaskForm {
    pub csrf_token: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description_md: String,
    pub project_id: Option<String>,
    pub priority: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateTaskForm {
    pub csrf_token: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description_md: String,
    pub project_id: Option<String>,
    pub priority: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub tags_csv: Option<String>,
    pub recurrence_frequency: Option<String>,
    pub recurrence_interval: Option<String>,
    pub recurrence_weekdays: Option<String>,
    pub recurrence_end_date: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct ActionForm {
    pub csrf_token: Option<String>,
    pub return_to: Option<String>,
}

#[derive(Deserialize)]
pub struct SubtaskForm {
    pub csrf_token: Option<String>,
    pub title: String,
    pub return_to: Option<String>,
}

pub async fn today_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    let today = today_str_in_tz(&user.timezone);
    render_task_view(
        &state,
        user,
        TaskView::Today,
        "today".to_string(),
        "Today".to_string(),
        "/today".to_string(),
        "Nothing due today".to_string(),
        "Add a task above with today's date, or review your Inbox.".to_string(),
        None,
        today,
        query,
    )
    .await
}

pub async fn inbox_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    render_task_view(
        &state,
        user,
        TaskView::Inbox,
        "inbox".to_string(),
        "Inbox".to_string(),
        "/inbox".to_string(),
        "Your inbox is clear".to_string(),
        "Quick tasks created without a project automatically land here.".to_string(),
        None,
        String::new(),
        query,
    )
    .await
}

pub async fn upcoming_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    render_task_view(
        &state,
        user,
        TaskView::Upcoming,
        "upcoming".to_string(),
        "Upcoming".to_string(),
        "/upcoming".to_string(),
        "No upcoming tasks".to_string(),
        "Schedule a future due date on any task to plan ahead.".to_string(),
        None,
        String::new(),
        query,
    )
    .await
}

pub async fn overdue_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    render_task_view(
        &state,
        user,
        TaskView::Overdue,
        "overdue".to_string(),
        "Overdue".to_string(),
        "/overdue".to_string(),
        "No overdue tasks".to_string(),
        "You are caught up on all scheduled deadlines.".to_string(),
        None,
        String::new(),
        query,
    )
    .await
}

pub async fn all_tasks_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    render_task_view(
        &state,
        user,
        TaskView::All,
        "all".to_string(),
        "All Tasks".to_string(),
        "/tasks".to_string(),
        "No active tasks yet".to_string(),
        "Type a task title above and press Enter to add your first task.".to_string(),
        None,
        String::new(),
        query,
    )
    .await
}

pub async fn completed_view(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    render_task_view(
        &state,
        user,
        TaskView::Completed,
        "completed".to_string(),
        "Completed".to_string(),
        "/completed".to_string(),
        "No completed tasks yet".to_string(),
        "Completed tasks appear here so you can review or reopen them.".to_string(),
        None,
        String::new(),
        query,
    )
    .await
}

pub async fn project_tasks_view(
    State(state): State<AppState>,
    user: AuthUser,
    Path(project_id): Path<i64>,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    let Some(project) = get_project(&state.pool, user.id, project_id).await? else {
        return Err(AppError::NotFound);
    };

    let empty_hint = if project.description.is_empty() {
        "Add a task above to assign it directly to this project.".to_string()
    } else {
        project.description.clone()
    };

    render_task_view(
        &state,
        user,
        TaskView::Project(project_id),
        format!("project-{project_id}"),
        project.name,
        format!("/projects/{project_id}"),
        "No open tasks in this project".to_string(),
        empty_hint,
        Some(project_id),
        String::new(),
        query,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn render_task_view(
    state: &AppState,
    user: AuthUser,
    view: TaskView,
    active_nav: String,
    page_title: String,
    view_path: String,
    empty_heading: String,
    empty_hint: String,
    default_project_id: Option<i64>,
    default_due_date: String,
    query: ListQuery,
) -> Result<Response, AppError> {
    let today = today_str_in_tz(&user.timezone);
    let sort = TaskSort::from_param(query.sort.as_deref());
    let filter_priority_num = parse_opt_i64(query.priority.as_deref());
    let filter = TaskFilter {
        priority: filter_priority_num,
        query: query.q.clone(),
    };

    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let tasks = list_tasks(&state.pool, user.id, view, &today, sort, &filter).await?;
    let (current_project, project_notes) = match view {
        TaskView::Project(pid) => {
            let proj = get_project(&state.pool, user.id, pid).await?;
            let notes = list_notes(
                &state.pool,
                user.id,
                &NoteFilter {
                    archived: false,
                    project_id: Some(pid),
                    ..Default::default()
                },
            )
            .await?;
            (proj, notes)
        }
        _ => (None, Vec::new()),
    };

    Ok(HtmlTemplate(TaskListTemplate {
        active_nav,
        page_title,
        view_path,
        empty_heading,
        empty_hint,
        default_project_id,
        default_due_date,
        is_completed_view: view == TaskView::Completed,
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        current_project,
        project_notes,
        tasks,
        sort: sort.as_str().to_string(),
        filter_priority: query.priority.unwrap_or_default(),
        filter_query: query.q.unwrap_or_default(),
    })
    .into_response())
}

pub async fn task_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<CreateTaskForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let task_id = create_task(
        &state.pool,
        user.id,
        CreateTaskInput {
            title: form.title,
            description_md: form.description_md,
            project_id: parse_opt_i64(form.project_id.as_deref()),
            priority: parse_opt_i64(form.priority.as_deref()).unwrap_or(0),
            due_date: form.due_date,
            due_time: form.due_time,
        },
    )
    .await?;

    let return_to = safe_return_to(form.return_to.as_deref(), "/inbox");

    if is_htmx(&headers) {
        let today = today_str_in_tz(&user.timezone);
        let Some(task) = get_task_item(&state.pool, user.id, task_id, &today).await? else {
            return Err(AppError::NotFound);
        };
        return Ok(HtmlTemplate(TaskItemTemplate { task, return_to }).into_response());
    }

    Ok(Redirect::to(&return_to).into_response())
}

pub async fn task_detail_panel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(task_id): Path<i64>,
    Query(query): Query<ReturnQuery>,
) -> Result<Response, AppError> {
    let Some(task) = get_task_detail(&state.pool, user.id, task_id).await? else {
        return Err(AppError::NotFound);
    };
    let projects = list_projects(&state.pool, user.id, false).await?;
    let return_to = safe_return_to(query.return_to.as_deref(), "/tasks");

    Ok(HtmlTemplate(TaskDetailTemplate {
        task,
        projects,
        csrf_token: user.csrf_token,
        return_to,
    })
    .into_response())
}

#[derive(Deserialize, Default)]
pub struct ReturnQuery {
    pub return_to: Option<String>,
}

pub async fn task_update(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Form(form): Form<UpdateTaskForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let recurrence = form.recurrence_frequency.map(|frequency| RecurrenceInput {
        frequency,
        interval_value: parse_opt_i64(form.recurrence_interval.as_deref()).unwrap_or(1),
        weekdays: form.recurrence_weekdays,
        end_date: form.recurrence_end_date,
    });

    update_task(
        &state.pool,
        user.id,
        task_id,
        UpdateTaskInput {
            title: form.title,
            description_md: form.description_md,
            project_id: parse_opt_i64(form.project_id.as_deref()),
            priority: parse_opt_i64(form.priority.as_deref()).unwrap_or(0),
            due_date: form.due_date,
            due_time: form.due_time,
            tags_csv: form.tags_csv,
            recurrence,
        },
    )
    .await?;

    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");
    if is_htmx(&headers) {
        let Some(task) = get_task_detail(&state.pool, user.id, task_id).await? else {
            return Err(AppError::NotFound);
        };
        let projects = list_projects(&state.pool, user.id, false).await?;
        let mut resp = HtmlTemplate(TaskDetailTemplate {
            task,
            projects,
            csrf_token: user.csrf_token,
            return_to,
        })
        .into_response();
        resp.headers_mut().insert(
            "hx-trigger",
            axum::http::HeaderValue::from_static("taskUpdated"),
        );
        return Ok(resp);
    }

    Ok(Redirect::to(&return_to).into_response())
}

pub async fn task_toggle(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Form(form): Form<ActionForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    toggle_task_complete(&state.pool, user.id, task_id, &user.timezone).await?;
    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");

    if is_htmx(&headers) {
        return Ok((StatusCode::OK, "").into_response());
    }
    Ok(Redirect::to(&return_to).into_response())
}

pub async fn task_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Form(form): Form<ActionForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_task(&state.pool, user.id, task_id).await?;
    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");

    if is_htmx(&headers) {
        return Ok((StatusCode::OK, "").into_response());
    }
    Ok(Redirect::to(&return_to).into_response())
}

pub async fn task_bulk_action(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    body: String,
) -> Result<Response, AppError> {
    let mut csrf_field: Option<String> = None;
    let mut action: Option<String> = None;
    let mut target_project: Option<i64> = None;
    let mut return_to: Option<String> = None;
    let mut task_ids: Vec<i64> = Vec::new();

    for (k, v) in parse_urlencoded_pairs(&body) {
        match k.as_str() {
            "csrf_token" => csrf_field = Some(v),
            "action" => action = Some(v),
            "project_id" => target_project = parse_opt_i64(Some(&v)),
            "return_to" => return_to = Some(v),
            "task_ids" => {
                if let Ok(id) = v.parse::<i64>() {
                    task_ids.push(id);
                }
            }
            _ => {}
        }
    }

    let provided = extract_header_csrf(&headers).or(csrf_field.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    match action.as_deref() {
        Some("complete") => {
            bulk_complete_tasks(&state.pool, user.id, &task_ids, true).await?;
        }
        Some("reopen") => {
            bulk_complete_tasks(&state.pool, user.id, &task_ids, false).await?;
        }
        Some("move") => {
            bulk_move_tasks(&state.pool, user.id, &task_ids, target_project).await?;
        }
        Some("delete") => {
            bulk_delete_tasks(&state.pool, user.id, &task_ids).await?;
        }
        _ => {
            return Err(AppError::BadRequest("Unknown bulk action.".to_string()));
        }
    }

    let target = safe_return_to(return_to.as_deref(), "/tasks");
    Ok(Redirect::to(&target).into_response())
}

pub async fn subtask_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Form(form): Form<SubtaskForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    add_subtask(&state.pool, user.id, task_id, &form.title).await?;
    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");

    if is_htmx(&headers) {
        let Some(task) = get_task_detail(&state.pool, user.id, task_id).await? else {
            return Err(AppError::NotFound);
        };
        let projects = list_projects(&state.pool, user.id, false).await?;
        return Ok(HtmlTemplate(TaskDetailTemplate {
            task,
            projects,
            csrf_token: user.csrf_token,
            return_to,
        })
        .into_response());
    }

    Ok(Redirect::to(&return_to).into_response())
}

pub async fn subtask_toggle(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(subtask_id): Path<i64>,
    Form(form): Form<ActionForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let task_id = toggle_subtask(&state.pool, user.id, subtask_id).await?;
    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");

    if is_htmx(&headers) {
        let Some(task) = get_task_detail(&state.pool, user.id, task_id).await? else {
            return Err(AppError::NotFound);
        };
        let projects = list_projects(&state.pool, user.id, false).await?;
        return Ok(HtmlTemplate(TaskDetailTemplate {
            task,
            projects,
            csrf_token: user.csrf_token,
            return_to,
        })
        .into_response());
    }

    Ok(Redirect::to(&return_to).into_response())
}

pub async fn subtask_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(subtask_id): Path<i64>,
    Form(form): Form<ActionForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let task_id = delete_subtask(&state.pool, user.id, subtask_id).await?;
    let return_to = safe_return_to(form.return_to.as_deref(), "/tasks");

    if is_htmx(&headers) {
        let Some(task) = get_task_detail(&state.pool, user.id, task_id).await? else {
            return Err(AppError::NotFound);
        };
        let projects = list_projects(&state.pool, user.id, false).await?;
        return Ok(HtmlTemplate(TaskDetailTemplate {
            task,
            projects,
            csrf_token: user.csrf_token,
            return_to,
        })
        .into_response());
    }

    Ok(Redirect::to(&return_to).into_response())
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.contains_key("hx-request")
}

fn parse_opt_i64(input: Option<&str>) -> Option<i64> {
    input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
}

fn safe_return_to(input: Option<&str>, fallback: &str) -> String {
    match input.map(str::trim) {
        Some(path) if path.starts_with('/') && !path.starts_with("//") => path.to_string(),
        _ => fallback.to_string(),
    }
}

fn parse_urlencoded_pairs(body: &str) -> Vec<(String, String)> {
    body.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let mut parts = pair.splitn(2, '=');
            let k = percent_decode(parts.next().unwrap_or(""));
            let v = percent_decode(parts.next().unwrap_or(""));
            (k, v)
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
