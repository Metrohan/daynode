use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Datelike;
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::calendar::{
    add_ics_connection, build_month_calendar, create_calendar_event, delete_calendar_event,
    delete_connection, list_connections, CalendarCell, CalendarConnection,
};
use crate::domain::google_cal::{
    build_google_oauth_url, exchange_google_code, push_event_to_google, sync_connection,
};
use crate::domain::project::{list_projects, Project};
use crate::domain::time::today_in_tz;
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "calendar/index.html")]
struct CalendarTemplate {
    active_nav: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    month_label: String,
    month_param: String,
    prev_month_param: String,
    next_month_param: String,
    today_str: String,
    cells: Vec<CalendarCell>,
    connections: Vec<CalendarConnection>,
    google_oauth_configured: bool,
    has_google_oauth_conn: bool,
    notice: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct CalendarQuery {
    pub month: Option<String>,
    pub notice: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateEventForm {
    pub csrf_token: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub event_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub push_google: Option<String>,
    pub month: Option<String>,
}

#[derive(Deserialize)]
pub struct IcsConnectForm {
    pub csrf_token: Option<String>,
    #[serde(default)]
    pub label: String,
    pub ics_url: String,
}

#[derive(Deserialize)]
pub struct CsrfMonthForm {
    pub csrf_token: Option<String>,
    pub month: Option<String>,
}

#[derive(Deserialize)]
pub struct GoogleCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

pub async fn calendar_page(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<CalendarQuery>,
) -> Result<Response, AppError> {
    let today = today_in_tz(&user.timezone);
    let (year, month) =
        parse_year_month(query.month.as_deref()).unwrap_or((today.year(), today.month()));
    let month_param = format!("{year}-{month:02}");

    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let cal = build_month_calendar(&state.pool, user.id, year, month, today).await?;
    let connections = list_connections(&state.pool, user.id).await?;
    let has_google_oauth_conn = connections.iter().any(|c| c.provider == "google_oauth");

    Ok(HtmlTemplate(CalendarTemplate {
        active_nav: "calendar",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        month_label: cal.month_label,
        month_param,
        prev_month_param: cal.prev_month_param,
        next_month_param: cal.next_month_param,
        today_str: today.format("%Y-%m-%d").to_string(),
        cells: cal.cells,
        connections,
        google_oauth_configured: state.config.google_oauth_configured(),
        has_google_oauth_conn,
        notice: query.notice,
    })
    .into_response())
}

pub async fn event_create(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<CreateEventForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let mut source = "local";
    let mut conn_id = None;
    let mut external_id = None;

    if form.push_google.as_deref() == Some("1") {
        if let Some((cid, ext)) = push_event_to_google(
            &state.pool,
            &state.config,
            user.id,
            &form.title,
            &form.description,
            &form.event_date,
            form.start_time.as_deref().filter(|s| !s.trim().is_empty()),
            form.end_time.as_deref().filter(|s| !s.trim().is_empty()),
            &user.timezone,
        )
        .await?
        {
            source = "google";
            conn_id = Some(cid);
            external_id = Some(ext);
        }
    }

    create_calendar_event(
        &state.pool,
        user.id,
        &form.title,
        &form.description,
        &form.event_date,
        form.start_time.as_deref(),
        form.end_time.as_deref(),
        source,
        conn_id,
        external_id.as_deref(),
    )
    .await?;

    Ok(Redirect::to(&month_redirect(form.month.as_deref(), None)).into_response())
}

pub async fn event_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(event_id): Path<i64>,
    Form(form): Form<CsrfMonthForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_calendar_event(&state.pool, user.id, event_id).await?;
    Ok(Redirect::to(&month_redirect(form.month.as_deref(), None)).into_response())
}

pub async fn google_oauth_start(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    // Bind OAuth state to the user's session CSRF token to prevent login/OAuth CSRF.
    let url = build_google_oauth_url(&state.config, &user.csrf_token)?;
    Ok(Redirect::to(&url).into_response())
}

pub async fn google_oauth_callback(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<GoogleCallbackQuery>,
) -> Result<Response, AppError> {
    if let Some(err) = query.error {
        return Ok(
            Redirect::to(&format!("/calendar?notice=Google+auth+cancelled:+{err}")).into_response(),
        );
    }

    verify_csrf(&user.csrf_token, query.state.as_deref())?;
    let Some(code) = query.code.as_deref().filter(|s| !s.is_empty()) else {
        return Err(AppError::BadRequest(
            "Missing Google authorization code.".to_string(),
        ));
    };

    let conn_id = exchange_google_code(&state.pool, &state.config, user.id, code).await?;
    let synced =
        sync_connection(&state.pool, &state.config, user.id, conn_id, &user.timezone).await?;

    Ok(Redirect::to(&format!(
        "/calendar?notice=Google+Calendar+connected+({synced}+events+synced)"
    ))
    .into_response())
}

pub async fn ics_connect(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<IcsConnectForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let conn_id = add_ics_connection(&state.pool, user.id, &form.label, &form.ics_url).await?;
    let notice =
        match sync_connection(&state.pool, &state.config, user.id, conn_id, &user.timezone).await {
            Ok(n) => format!("ICS feed connected ({n} events synced)"),
            Err(_) => "ICS feed saved (sync failed — verify URL)".to_string(),
        };

    Ok(Redirect::to(&month_redirect(None, Some(&notice))).into_response())
}

pub async fn connection_sync(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(conn_id): Path<i64>,
    Form(form): Form<CsrfMonthForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let synced =
        sync_connection(&state.pool, &state.config, user.id, conn_id, &user.timezone).await?;
    let notice = format!("Synced {synced} events");
    Ok(Redirect::to(&month_redirect(form.month.as_deref(), Some(&notice))).into_response())
}

pub async fn connection_delete(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(conn_id): Path<i64>,
    Form(form): Form<CsrfMonthForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    delete_connection(&state.pool, user.id, conn_id).await?;
    Ok(Redirect::to(&month_redirect(
        form.month.as_deref(),
        Some("Calendar disconnected"),
    ))
    .into_response())
}

fn parse_year_month(raw: Option<&str>) -> Option<(i32, u32)> {
    let (y, m) = raw?.trim().split_once('-')?;
    let year: i32 = y.parse().ok()?;
    let month: u32 = m.parse().ok()?;
    if (1..=12).contains(&month) && (2000..=2100).contains(&year) {
        Some((year, month))
    } else {
        None
    }
}

fn month_redirect(month: Option<&str>, notice: Option<&str>) -> String {
    let mut params = Vec::new();
    if let Some((y, m)) = parse_year_month(month) {
        params.push(format!("month={y}-{m:02}"));
    }
    if let Some(n) = notice {
        params.push(format!("notice={}", n.replace(' ', "+")));
    }
    if params.is_empty() {
        "/calendar".to_string()
    } else {
        format!("/calendar?{}", params.join("&"))
    }
}
