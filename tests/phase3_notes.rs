use axum::body::Body;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;

async fn setup_authed_app() -> (axum::Router, sqlx::SqlitePool, String, String) {
    let pool = init_pool("sqlite::memory:")
        .await
        .expect("init in-memory sqlite pool");
    let app = build_router(AppState::new(pool.clone(), Config::test_default()));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/setup")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "username=meto&password=strongpassword123&password_confirm=strongpassword123",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let cookie = resp
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let today_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/today")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let html = body_string(today_resp).await;
    let marker = r#"<meta name="csrf-token" content=""#;
    let start = html.find(marker).unwrap() + marker.len();
    let end = html[start..].find('"').unwrap() + start;
    let csrf = html[start..end].to_string();

    (app, pool, cookie, csrf)
}

async fn body_string(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn notes_autosave_pin_archive_export_and_convert_to_task() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // Create a note with tags.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=EVNODE+Runbook&tags_csv=homelab,+debian"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let note_id: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'EVNODE Runbook'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Autosave via HTMX with Markdown checklist + XSS attempt.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/save"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header("hx-request", "true")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=EVNODE+Runbook&tags_csv=homelab,debian&content_md=-+%5B+%5D+Check+Beszel%0A%0A%3Cscript%3Ealert(1)%3C/script%3E",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let preview = body_string(resp).await;
    assert!(preview.contains("Saved ("));
    assert!(preview.contains("Check Beszel"));
    assert!(!preview.contains("<script>"));

    // Pin note.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/pin"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let pinned: i64 = sqlx::query_scalar("SELECT is_pinned FROM notes WHERE id = ?")
        .bind(note_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pinned, 1);

    // Export as Markdown.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/notes/{note_id}/export"))
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get(CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("text/markdown"));
    assert!(resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("evnode-runbook.md"));
    let exported = body_string(resp).await;
    assert!(exported.contains("# EVNODE Runbook"));
    assert!(exported.contains("Check Beszel"));

    // Convert note to task and verify link + tag copy.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/convert-to-task"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let linked_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task_notes WHERE note_id = ?")
        .bind(note_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(linked_count, 1);

    // Archive note and verify it moves to archived filter.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/archive"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let active_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/notes")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(!active_html.contains("EVNODE Runbook"));

    let archived_html = body_string(
        app.oneshot(
            Request::builder()
                .uri("/notes?archived=1")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert!(archived_html.contains("EVNODE Runbook"));
}

#[tokio::test]
async fn fts5_workspace_search_handles_tasks_notes_and_punctuation() {
    let (app, _, cookie, csrf) = setup_authed_app().await;

    // Create a task and a note sharing the keyword "NetBird".
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Configure+NetBird+tunnel"))
                .unwrap(),
        )
        .await
        .unwrap();

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=NetBird+Peer+Keys&content_md=Mesh+routing",
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // Normal FTS5 query finds both.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/search?q=NetBird")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body_string(resp).await;
    assert!(html.contains("Configure NetBird tunnel"));
    assert!(html.contains("NetBird Peer Keys"));

    // Malformed FTS5 operator characters must never trigger a 500 error.
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/search?q=%22NetBird%22+OR+(*)+:")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}
