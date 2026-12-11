use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, patch, post};
use axum::Router;
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use crate::auth::handlers as auth_handlers;
use crate::auth::rate_limit::LoginRateLimiter;
use crate::config::Config;
use crate::web;
use crate::web::api as api_handlers;
use crate::web::calendar as calendar_handlers;
use crate::web::home as home_handlers;
use crate::web::notes as note_handlers;
use crate::web::projects as project_handlers;
use crate::web::search as search_handlers;
use crate::web::settings as settings_handlers;
use crate::web::tasks as task_handlers;
use crate::web::timeline as timeline_handlers;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: Arc<Config>,
    pub rate_limiter: Arc<LoginRateLimiter>,
}

impl AppState {
    pub fn new(pool: SqlitePool, config: Config) -> Self {
        Self {
            pool,
            config: Arc::new(config),
            rate_limiter: Arc::new(LoginRateLimiter::new(5, Duration::from_secs(15 * 60))),
        }
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        // Health check
        .route("/healthz", get(web::healthz))
        // Static assets (embedded in binary, no CDN)
        .route("/static/app.css", get(web::assets::serve_css))
        .route("/static/app.js", get(web::assets::serve_js))
        .route("/static/highlight.js", get(web::assets::serve_highlight))
        .route("/static/postit.js", get(web::assets::serve_postit))
        .route("/static/htmx.min.js", get(web::assets::serve_htmx))
        .route("/favicon.svg", get(web::assets::serve_favicon))
        .route("/manifest.json", get(web::assets::serve_manifest))
        .route("/sw.js", get(web::assets::serve_sw))
        // Auth routes
        .route(
            "/setup",
            get(auth_handlers::setup_page).post(auth_handlers::setup_submit),
        )
        .route(
            "/login",
            get(auth_handlers::login_page).post(auth_handlers::login_submit),
        )
        .route("/logout", post(auth_handlers::logout_submit))
        // Home Dashboard, PWA Share Target & Task views
        .route("/", get(home_handlers::home_page))
        .route("/share", get(home_handlers::share_target))
        .route("/today", get(task_handlers::today_view))
        .route("/inbox", get(task_handlers::inbox_view))
        .route("/upcoming", get(task_handlers::upcoming_view))
        .route("/overdue", get(task_handlers::overdue_view))
        .route(
            "/tasks",
            get(task_handlers::all_tasks_view).post(task_handlers::task_create),
        )
        .route("/tasks/bulk", post(task_handlers::task_bulk_action))
        .route("/tasks/{id}", get(task_handlers::task_detail_panel))
        .route("/tasks/{id}/update", post(task_handlers::task_update))
        .route("/tasks/{id}/toggle", post(task_handlers::task_toggle))
        .route("/tasks/{id}/delete", post(task_handlers::task_delete))
        .route("/tasks/{id}/subtasks", post(task_handlers::subtask_create))
        .route("/subtasks/{id}/toggle", post(task_handlers::subtask_toggle))
        .route("/subtasks/{id}/delete", post(task_handlers::subtask_delete))
        .route("/completed", get(task_handlers::completed_view))
        // Projects
        .route(
            "/projects",
            get(project_handlers::projects_index).post(project_handlers::project_create),
        )
        .route("/projects/{id}", get(task_handlers::project_tasks_view))
        .route(
            "/projects/{id}/priority",
            post(project_handlers::project_set_priority),
        )
        .route(
            "/projects/{id}/update",
            post(project_handlers::project_update),
        )
        .route(
            "/projects/{id}/archive",
            post(project_handlers::project_toggle_archive),
        )
        .route(
            "/projects/{id}/delete",
            post(project_handlers::project_delete),
        )
        // Notes & FTS5 Search
        .route(
            "/notes",
            get(note_handlers::notes_index).post(note_handlers::note_create),
        )
        .route("/notes/reorder", post(note_handlers::notes_reorder))
        .route("/notes/{id}", get(note_handlers::note_editor))
        .route("/notes/{id}/save", post(note_handlers::note_save))
        .route("/notes/{id}/pin", post(note_handlers::note_toggle_pin))
        .route("/notes/{id}/color", post(note_handlers::note_set_color))
        .route(
            "/notes/{id}/assign-project",
            post(note_handlers::note_assign_project),
        )
        .route(
            "/notes/{id}/archive",
            post(note_handlers::note_toggle_archive),
        )
        .route("/notes/{id}/delete", post(note_handlers::note_delete))
        .route(
            "/notes/{id}/convert-to-task",
            post(note_handlers::note_convert_to_task),
        )
        .route("/notes/{id}/link-task", post(note_handlers::note_link_task))
        .route(
            "/notes/{id}/unlink-task/{task_id}",
            post(note_handlers::note_unlink_task),
        )
        .route("/notes/{id}/export", get(note_handlers::note_export_md))
        .route("/search", get(search_handlers::search_page))
        // Weekly Project Timeline
        .route("/timeline", get(timeline_handlers::timeline_page))
        .route("/timeline/blocks", post(timeline_handlers::block_create))
        .route(
            "/timeline/blocks/{id}/move",
            post(timeline_handlers::block_move),
        )
        .route(
            "/timeline/blocks/{id}/delete",
            post(timeline_handlers::block_delete),
        )
        // Calendar & Google Calendar (OAuth2 + ICS)
        .route("/calendar", get(calendar_handlers::calendar_page))
        .route("/calendar/events", post(calendar_handlers::event_create))
        .route(
            "/calendar/events/{id}/delete",
            post(calendar_handlers::event_delete),
        )
        .route(
            "/calendar/google/connect",
            get(calendar_handlers::google_oauth_start),
        )
        .route(
            "/calendar/google/callback",
            get(calendar_handlers::google_oauth_callback),
        )
        .route("/calendar/ics", post(calendar_handlers::ics_connect))
        .route(
            "/calendar/connections/{id}/sync",
            post(calendar_handlers::connection_sync),
        )
        .route(
            "/calendar/connections/{id}/delete",
            post(calendar_handlers::connection_delete),
        )
        // Settings, API Tokens, Backup & Portability
        .route("/settings", get(settings_handlers::settings_page))
        .route(
            "/settings/preferences",
            post(settings_handlers::update_preferences),
        )
        .route("/settings/tokens", post(settings_handlers::create_token))
        .route(
            "/settings/tokens/{id}/revoke",
            post(settings_handlers::revoke_token),
        )
        // JSON REST API v1 (Bearer token auth for Claude, Codex, Antigravity & MetoOS)
        .route("/api/v1/me", get(api_handlers::me))
        .route(
            "/api/v1/projects",
            get(api_handlers::projects_list).post(api_handlers::projects_create),
        )
        .route(
            "/api/v1/projects/{id}",
            patch(api_handlers::projects_patch).delete(api_handlers::projects_delete),
        )
        .route(
            "/api/v1/tasks",
            get(api_handlers::tasks_list).post(api_handlers::tasks_create),
        )
        .route(
            "/api/v1/tasks/{id}",
            get(api_handlers::tasks_get)
                .patch(api_handlers::tasks_patch)
                .delete(api_handlers::tasks_delete),
        )
        .route(
            "/api/v1/tasks/{id}/toggle",
            post(api_handlers::tasks_toggle),
        )
        .route(
            "/api/v1/tasks/{id}/subtasks",
            post(api_handlers::subtasks_create),
        )
        .route(
            "/api/v1/subtasks/{id}/toggle",
            post(api_handlers::subtasks_toggle),
        )
        .route(
            "/api/v1/subtasks/{id}",
            delete(api_handlers::subtasks_delete),
        )
        .route(
            "/api/v1/notes",
            get(api_handlers::notes_list).post(api_handlers::notes_create),
        )
        .route(
            "/api/v1/notes/{id}",
            get(api_handlers::notes_get)
                .patch(api_handlers::notes_patch)
                .delete(api_handlers::notes_delete),
        )
        .route(
            "/api/v1/notes/{id}/links",
            post(api_handlers::notes_link_task),
        )
        .route(
            "/api/v1/notes/{id}/links/{task_id}",
            delete(api_handlers::notes_unlink_task),
        )
        .route("/api/v1/timeline", get(api_handlers::timeline_get))
        .route(
            "/api/v1/timeline/blocks",
            post(api_handlers::timeline_create_block),
        )
        .route(
            "/api/v1/timeline/blocks/{id}",
            patch(api_handlers::timeline_patch_block)
                .delete(api_handlers::timeline_delete_block),
        )
        .route("/api/v1/calendar", get(api_handlers::calendar_get))
        .route(
            "/api/v1/calendar/events",
            post(api_handlers::calendar_create_event),
        )
        .route(
            "/api/v1/calendar/events/{id}",
            patch(api_handlers::calendar_patch_event)
                .delete(api_handlers::calendar_delete_event),
        )
        .route("/api/v1/search", get(api_handlers::search))
        .route(
            "/settings/backup/sqlite",
            get(settings_handlers::download_sqlite_backup),
        )
        .route(
            "/settings/export/tasks.json",
            get(settings_handlers::download_tasks_json),
        )
        .route(
            "/settings/export/tasks.csv",
            get(settings_handlers::download_tasks_csv),
        )
        .route(
            "/settings/export/notes.md",
            get(settings_handlers::download_notes_markdown),
        )
        .route(
            "/settings/export/workspace.json",
            get(settings_handlers::download_workspace_json),
        )
        .route(
            "/settings/import/workspace",
            post(settings_handlers::import_workspace),
        )
        .with_state(state)
        .layer(middleware::from_fn(security_headers))
        .layer(RequestBodyLimitLayer::new(2 * 1024 * 1024))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();

    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' data:; font-src 'self'; frame-ancestors 'none'; \
             base-uri 'self'; form-action 'self'",
        ),
    );

    response
}
