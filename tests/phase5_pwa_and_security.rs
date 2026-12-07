use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;

#[tokio::test]
async fn pwa_manifest_service_worker_and_embedded_assets_served_locally() {
    let pool = init_pool("sqlite::memory:").await.unwrap();
    let app = build_router(AppState::new(pool, Config::test_default()));

    for (path, expected_ct) in [
        ("/manifest.json", "application/manifest+json"),
        ("/sw.js", "application/javascript"),
        ("/static/app.css", "text/css"),
        ("/static/app.js", "application/javascript"),
        ("/static/highlight.js", "application/javascript"),
        ("/static/htmx.min.js", "application/javascript"),
        ("/favicon.svg", "image/svg+xml"),
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "asset {path} must return 200"
        );
        let ct = resp.headers().get(CONTENT_TYPE).unwrap().to_str().unwrap();
        assert!(
            ct.contains(expected_ct),
            "unexpected content-type for {path}: {ct}"
        );
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        assert!(!bytes.is_empty(), "asset {path} must not be empty");
    }
}
