use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::NaiveDate;
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::project::{list_projects, Project};
use crate::domain::time::today_in_tz;
use crate::domain::timeline::{
    create_timeline_block, delete_timeline_block, get_week_timeline, move_timeline_block,
    CreateTimelineBlockInput, ProjectWeekSummary, WeekDayColumn,
};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "timeline/index.html")]
struct TimelineTemplate {
    active_nav: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    monday_str: String,
    sunday_str: String,
    prev_week_str: String,
    next_week_str: String,
    days: Vec<WeekDayColumn>,
    summaries: Vec<ProjectWeekSummary>,
}

#[derive(Deserialize, Default)]
pub struct TimelineQuery {
    pub week: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateBlockForm {
    pub csrf_token: Option<String>,
    pub project_id: i64,
    pub block_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    #[serde(default)]
    pub title: String,
    pub week: Option<String>,
}

#[derive(Deserialize)]
pub struct MoveBlockForm {
    pub csrf_token: Option<String>,
    pub block_date: String,
    pub week: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteBlockForm {
    pub csrf_token: Option<String>,
    pub week: Option<String>,
}

pub async fn timeline_page(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<TimelineQuery>,
) -> Result<Response, AppError> {
    let today = today_in_tz(&user.timezone);
    let anchor = query
        .week
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
        .unwrap_or(today);

    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let week = get_week_timeline(&state.pool, user.id, anchor, today).await?;

    Ok(HtmlTemplate(TimelineTemplate {
        active_nav: "timeline",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        monday_str: week.monday_str,
        sunday_str: week.sunday_str,
        prev_week_str: week.prev_week_str,
        next_week_str: week.next_week_str,
        days: week.days,
        summaries: week.summaries,
    })
    .into_response())
}

pub async fn block_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<CreateBlockForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    create_timeline_block(
        &state.pool,
        user.id,
        CreateTimelineBlockInput {
            project_id: form.project_id,
            block_date: form.block_date,
            start_time: form.start_time,
            end_time: form.end_time,
            title: form.title,
        },
    )
    .await?;

    Ok(Redirect::to(&week_redirect(form.week.as_deref())).into_response())
}

pub async fn block_move(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
    Form(form): Form<MoveBlockForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    move_timeline_block(&state.pool, user.id, block_id, &form.block_date).await?;
    Ok(Redirect::to(&week_redirect(form.week.as_deref())).into_response())
}

pub async fn block_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(block_id): Path<i64>,
    Form(form): Form<DeleteBlockForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_timeline_block(&state.pool, user.id, block_id).await?;
    Ok(Redirect::to(&week_redirect(form.week.as_deref())).into_response())
}

fn week_redirect(week: Option<&str>) -> String {
    match week.map(str::trim).filter(|s| !s.is_empty()) {
        Some(w) if NaiveDate::parse_from_str(w, "%Y-%m-%d").is_ok() => {
            format!("/timeline?week={w}")
        }
        _ => "/timeline".to_string(),
    }
}
