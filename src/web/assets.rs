use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

const APP_CSS: &str = include_str!("../../static/app.css");
const APP_JS: &str = include_str!("../../static/app.js");
const HIGHLIGHT_JS: &str = include_str!("../../static/highlight.js");
const POSTIT_JS: &str = include_str!("../../static/postit.js");
const HTMX_JS: &str = include_str!("../../static/htmx.min.js");
const FAVICON_SVG: &str = include_str!("../../static/favicon.svg");
const MANIFEST_JSON: &str = include_str!("../../static/manifest.json");
const SERVICE_WORKER_JS: &str = include_str!("../../static/sw.js");

pub async fn serve_css() -> Response {
    asset_response(APP_CSS, "text/css; charset=utf-8")
}

pub async fn serve_js() -> Response {
    asset_response(APP_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_highlight() -> Response {
    asset_response(HIGHLIGHT_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_postit() -> Response {
    asset_response(POSTIT_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_htmx() -> Response {
    asset_response(HTMX_JS, "application/javascript; charset=utf-8")
}

pub async fn serve_favicon() -> Response {
    asset_response(FAVICON_SVG, "image/svg+xml")
}

pub async fn serve_manifest() -> Response {
    asset_response(MANIFEST_JSON, "application/manifest+json; charset=utf-8")
}

pub async fn serve_sw() -> Response {
    let mut resp = (StatusCode::OK, SERVICE_WORKER_JS).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert("service-worker-allowed", HeaderValue::from_static("/"));
    resp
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
