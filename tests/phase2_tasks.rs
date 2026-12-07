use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use chrono::Duration;
use http_body_util::BodyExt;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;
use daynode::domain::time::today_in_tz;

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
async fn task_views_and_csrf_protection() {
    let (app, _, cookie, csrf) = setup_authed_app().await;

    // Missing CSRF token on task creation must fail with 403.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Unauthorized+Task"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let today = today_in_tz("Europe/Istanbul");
    let yesterday = (today - Duration::days(1)).format("%Y-%m-%d").to_string();
    let today_str = today.format("%Y-%m-%d").to_string();
    let tomorrow = (today + Duration::days(1)).format("%Y-%m-%d").to_string();

    // 1. Quick task without project -> Inbox.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header("hx-request", "true")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Inbox+Capture&priority=1"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let partial = body_string(resp).await;
    assert!(partial.contains("Inbox Capture"));

    // 2. Overdue task.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "title=Overdue+Item&due_date={yesterday}&priority=3"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // 3. Today task.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "title=Today+Item&due_date={today_str}&due_time=14:30"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // 4. Upcoming task.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("title=Future+Item&due_date={tomorrow}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // Verify Today view includes Today + Overdue, not Future.
    let today_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/today")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(today_html.contains("Today Item"));
    assert!(today_html.contains("Overdue Item"));
    assert!(!today_html.contains("Future Item"));

    // Verify Overdue view includes only Overdue.
    let overdue_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/overdue")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(overdue_html.contains("Overdue Item"));
    assert!(!overdue_html.contains("Today Item"));

    // Verify Upcoming view includes Future, not Today.
    let upcoming_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/upcoming")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(upcoming_html.contains("Future Item"));
    assert!(!upcoming_html.contains("Today Item"));
}

#[tokio::test]
async fn task_markdown_sanitization_subtasks_and_bulk_operations() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // Create a project.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/projects")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "name=Homelab&color=%232563eb&description=EVNODE+ops",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let project_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'Homelab'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Create two tasks.
    for title in ["Task One", "Task Two"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/tasks")
                    .header(COOKIE, &cookie)
                    .header("x-csrf-token", &csrf)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("title={title}")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    }

    let task_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM tasks ORDER BY id ASC")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(task_ids.len(), 2);
    let t1 = task_ids[0];
    let t2 = task_ids[1];

    // Update Task One with Markdown + XSS payload.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/tasks/{t1}/update"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header("hx-request", "true")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=Task+One+Updated&priority=3&description_md=**Bold**+<script>alert(1)</script>",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let detail_html = body_string(resp).await;
    assert!(detail_html.contains("<strong>Bold</strong>"));
    assert!(!detail_html.contains("<script>"));

    // Add and toggle a subtask on Task One.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/tasks/{t1}/subtasks"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header("hx-request", "true")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Check+disk+space"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let detail_html = body_string(resp).await;
    assert!(detail_html.contains("Check disk space"));

    let sub_id: i64 = sqlx::query_scalar("SELECT id FROM subtasks WHERE task_id = ?")
        .bind(t1)
        .fetch_one(&pool)
        .await
        .unwrap();

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/subtasks/{sub_id}/toggle"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header("hx-request", "true")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let sub_done: i64 = sqlx::query_scalar("SELECT is_completed FROM subtasks WHERE id = ?")
        .bind(sub_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sub_done, 1);

    // Bulk move both tasks into Homelab project.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks/bulk")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "action=move&project_id={project_id}&task_ids={t1}&task_ids={t2}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let proj_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/projects/{project_id}"))
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(proj_html.contains("Task One Updated"));
    assert!(proj_html.contains("Task Two"));

    // Bulk complete Task Two, verify it moves to /completed.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks/bulk")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("action=complete&task_ids={t2}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let completed_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/completed")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(completed_html.contains("Task Two"));

    // Deleting project returns its tasks to Inbox (project_id = NULL).
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/projects/{project_id}/delete"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let inbox_html = body_string(
        app.oneshot(
            Request::builder()
                .uri("/inbox")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert!(inbox_html.contains("Task One Updated"));
}
