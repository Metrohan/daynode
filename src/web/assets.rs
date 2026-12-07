use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

const APP_CSS: &str = include_str!("../../static/app.css");
const APP_JS: &str = include_str!("../../static/app.js");
const HIGHLIGHT_JS: &str = include_str!("../../static/highlight.js");
const HTMX_JS: &str = include_str!("../../static/htmx.min.js");
const FAVICON_SVG: &str = include_str!("../../static/favicon.svg");

pub async fn serve_css() -> Response {
    asset_response(APP_CSS, "text/css; charset=utf-8")
}

pub async fn serve_js() -> Response {
    asset_response(APP_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_highlight() -> Response {
    asset_response(HIGHLIGHT_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_htmx() -> Response {
    asset_response(HTMX_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_favicon() -> Response {
    asset_response(FAVICON_SVG, "image/svg+xml")
}

fn asset_response(body: &'static str, content_type: &'static str) -> Response {
    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    resp.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    resp
}
