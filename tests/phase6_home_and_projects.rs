use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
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

    let home_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(home_resp.status(), StatusCode::OK);
    let html = body_string(home_resp).await;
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
async fn home_quick_note_transfer_to_project_hub_and_priority_ordering() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // 1. Create two projects: Low ("Archive Prep") and Focus ("Thesis").
    for (name, priority) in [("Archive Prep", "0"), ("Thesis", "3")] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/projects")
                    .header(COOKIE, &cookie)
                    .header("x-csrf-token", &csrf)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("name={name}&priority={priority}")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    }

    let thesis_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'Thesis'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let archive_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'Archive Prep'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Home lists "Thesis" (Focus) before "Archive Prep" (Low).
    let home_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(
        home_html.find("Thesis").unwrap() < home_html.find("Archive Prep").unwrap(),
        "Focus project must appear before Low priority project on Home"
    );

    // 2. Capture an instant quick note from Home without assigning a project.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=Dataset+Ideas&content_md=Try+MobileNetV3&return_to=/",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let note_id: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Dataset Ideas'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Unassigned quick note appears in /notes?unassigned=1.
    let unassigned_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/notes?unassigned=1")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(unassigned_html.contains("Dataset Ideas"));

    // 3. Transfer the instant note into the "Thesis" project.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/assign-project"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("project_id={thesis_id}&return_to=/")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // Opening Project Hub (/projects/{thesis_id}) must display the transferred note!
    let hub_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/projects/{thesis_id}"))
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(hub_html.contains("Project Notes (1)"));
    assert!(hub_html.contains("Dataset Ideas"));
    assert!(hub_html.contains("Try MobileNetV3"));

    // 4. Boost "Archive Prep" priority to Focus (3) and drop "Thesis" to Low (0).
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/projects/{archive_id}/priority"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("priority=3&return_to=/projects"))
                .unwrap(),
        )
        .await
        .unwrap();

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/projects/{thesis_id}/priority"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("priority=0&return_to=/projects"))
                .unwrap(),
        )
        .await
        .unwrap();

    let projects_html = body_string(
        app.oneshot(
            Request::builder()
                .uri("/projects")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert!(
        projects_html.find("Archive Prep").unwrap() < projects_html.find("Thesis").unwrap(),
        "Updated priority must immediately reorder projects"
    );
}
