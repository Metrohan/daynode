use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use crate::auth::handlers as auth_handlers;
use crate::auth::rate_limit::LoginRateLimiter;
use crate::config::Config;
use crate::web;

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
        .route("/static/htmx.min.js", get(web::assets::serve_htmx))
        .route("/favicon.svg", get(web::assets::serve_favicon))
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
        // Authenticated workspace views
        .route("/", get(web::root_redirect))
        .route("/today", get(web::today_view))
        .route("/inbox", get(web::inbox_view))
        .route("/upcoming", get(web::upcoming_view))
        .route("/overdue", get(web::overdue_view))
        .route("/tasks", get(web::all_tasks_view))
        .route("/completed", get(web::completed_view))
        .route("/notes", get(web::notes_view))
        .route("/projects", get(web::projects_view))
        .route("/settings", get(web::settings_view))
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
