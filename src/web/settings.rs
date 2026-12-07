use std::str::FromStr;

use askama::Template;
use axum::extract::{Form, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Utc;
use chrono_tz::Tz;
use serde::Deserialize;

use crate::app::AppState;
use crate::auth::api_token::{create_api_token, list_api_tokens, revoke_api_token, ApiTokenInfo};
use crate::auth::csrf::{extract_header_csrf, verify_csrf};
use crate::auth::AuthUser;
use crate::domain::portability::{
    create_sqlite_backup_bytes, export_all_notes_markdown, export_tasks_csv, export_workspace,
    import_workspace_json,
};
use crate::domain::project::{list_projects, Project};
use crate::error::AppError;
use crate::web::templates::HtmlTemplate;

#[derive(Template)]
#[template(path = "settings/index.html")]
struct SettingsTemplate {
    active_nav: &'static str,
    username: String,
    csrf_token: String,
    theme: String,
    timezone: String,
    sidebar_projects: Vec<Project>,
    api_tokens: Vec<ApiTokenInfo>,
    new_token: Option<String>,
    notice: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct SettingsQuery {
    pub notice: Option<String>,
}

#[derive(Deserialize)]
pub struct PreferencesForm {
    pub csrf_token: Option<String>,
    pub timezone: String,
    pub theme: String,
}

#[derive(Deserialize)]
pub struct ImportWorkspaceForm {
    pub csrf_token: Option<String>,
    pub workspace_json: String,
}

#[derive(Deserialize)]
pub struct CreateTokenForm {
    pub csrf_token: Option<String>,
    pub name: String,
}

#[derive(Deserialize)]
pub struct CsrfOnlyForm {
    pub csrf_token: Option<String>,
}

pub async fn settings_page(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<SettingsQuery>,
) -> Result<Response, AppError> {
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let api_tokens = list_api_tokens(&state.pool, user.id).await?;
    Ok(HtmlTemplate(SettingsTemplate {
        active_nav: "settings",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        api_tokens,
        new_token: None,
        notice: query.notice,
    })
    .into_response())
}

pub async fn create_token(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<CreateTokenForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let (raw_token, _info) = create_api_token(&state.pool, user.id, &form.name).await?;
    let sidebar_projects = list_projects(&state.pool, user.id, false).await?;
    let api_tokens = list_api_tokens(&state.pool, user.id).await?;

    Ok(HtmlTemplate(SettingsTemplate {
        active_nav: "settings",
        username: user.username,
        csrf_token: user.csrf_token,
        theme: user.theme,
        timezone: user.timezone,
        sidebar_projects,
        api_tokens,
        new_token: Some(raw_token),
        notice: Some("API token created. Copy it now — it will not be shown again.".to_string()),
    })
    .into_response())
}

pub async fn revoke_token(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    axum::extract::Path(token_id): axum::extract::Path<i64>,
    Form(form): Form<CsrfOnlyForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    revoke_api_token(&state.pool, user.id, token_id).await?;
    Ok(Redirect::to("/settings?notice=API+token+revoked").into_response())
}

pub async fn update_preferences(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<PreferencesForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let tz = form.timezone.trim();
    Tz::from_str(tz).map_err(|_| AppError::BadRequest(format!("Invalid IANA timezone: {tz}")))?;

    let theme = match form.theme.trim() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    };

    let now = Utc::now().to_rfc3339();
    sqlx::query("UPDATE users SET timezone = ?, theme = ?, updated_at = ? WHERE id = ?")
        .bind(tz)
        .bind(theme)
        .bind(&now)
        .bind(user.id)
        .execute(&state.pool)
        .await?;

    Ok(Redirect::to("/settings?notice=Preferences+saved").into_response())
}

pub async fn download_sqlite_backup(
    State(state): State<AppState>,
    _user: AuthUser,
) -> Result<Response, AppError> {
    let bytes = create_sqlite_backup_bytes(&state.pool).await?;
    let date = Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("daynode-backup-{date}.db");
    Ok(attachment_response(
        bytes,
        "application/vnd.sqlite3",
        &filename,
    ))
}

pub async fn download_tasks_json(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let ws = export_workspace(&state.pool, user.id).await?;
    let json = serde_json::to_string_pretty(&ws.tasks)
        .map_err(|e| AppError::Internal(format!("json serialize error: {e}")))?;
    Ok(attachment_response(
        json.into_bytes(),
        "application/json; charset=utf-8",
        "daynode-tasks.json",
    ))
}

pub async fn download_tasks_csv(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let csv = export_tasks_csv(&state.pool, user.id).await?;
    Ok(attachment_response(
        csv.into_bytes(),
        "text/csv; charset=utf-8",
        "daynode-tasks.csv",
    ))
}

pub async fn download_notes_markdown(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let md = export_all_notes_markdown(&state.pool, user.id).await?;
    Ok(attachment_response(
        md.into_bytes(),
        "text/markdown; charset=utf-8",
        "daynode-notes.md",
    ))
}

pub async fn download_workspace_json(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, AppError> {
    let ws = export_workspace(&state.pool, user.id).await?;
    let json = serde_json::to_string_pretty(&ws)
        .map_err(|e| AppError::Internal(format!("json serialize error: {e}")))?;
    Ok(attachment_response(
        json.into_bytes(),
        "application/json; charset=utf-8",
        "daynode-workspace.json",
    ))
}

pub async fn import_workspace(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Form(form): Form<ImportWorkspaceForm>,
) -> Result<Response, AppError> {
    let provided = extract_header_csrf(&headers).or(form.csrf_token.as_deref());
    verify_csrf(&user.csrf_token, provided)?;

    let summary = import_workspace_json(&state.pool, user.id, &form.workspace_json).await?;
    let msg = format!(
        "/settings?notice=Imported+{}+projects,+{}+tasks,+{}+notes",
        summary.projects, summary.tasks, summary.notes
    );
    Ok(Redirect::to(&msg).into_response())
}

fn attachment_response(bytes: Vec<u8>, content_type: &'static str, filename: &str) -> Response {
    let mut resp = (StatusCode::OK, bytes).into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(val) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(CONTENT_DISPOSITION, val);
    }
    resp
}
