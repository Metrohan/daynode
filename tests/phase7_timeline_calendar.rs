use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;
use daynode::domain::google_cal::{parse_ics_events, upsert_synced_events};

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
async fn weekly_timeline_distributes_and_moves_project_blocks() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // Create a project.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/projects")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("name=GoSellerGo&color=%232563eb&priority=3"))
                .unwrap(),
        )
        .await
        .unwrap();

    let project_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'GoSellerGo'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Place a 3-hour block on Monday 2026-12-07.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/timeline/blocks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "project_id={project_id}&block_date=2026-12-07&start_time=09:00&end_time=12:00&title=SQS+sprint&week=2026-12-07"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let timeline_html = body_string(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/timeline?week=2026-12-07")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert!(timeline_html.contains("GoSellerGo"));
    assert!(timeline_html.contains("SQS sprint"));
    assert!(timeline_html.contains("1 blocks · 3h"));

    // Move block to Wednesday 2026-12-09.
    let block_id: i64 = sqlx::query_scalar("SELECT id FROM timeline_blocks LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/timeline/blocks/{block_id}/move"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("block_date=2026-12-09&week=2026-12-07"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let moved_date: String =
        sqlx::query_scalar("SELECT block_date FROM timeline_blocks WHERE id = ?")
            .bind(block_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(moved_date, "2026-12-09");
}

#[tokio::test]
async fn calendar_merges_tasks_timeline_local_and_synced_google_ics_events() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // 1. Add a dated task on 2026-12-10.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Submit+Paper&due_date=2026-12-10"))
                .unwrap(),
        )
        .await
        .unwrap();

    // 2. Add a local calendar event on 2026-12-12.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/calendar/events")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=Advisor+Meeting&event_date=2026-12-12&start_time=15:00&end_time=16:00&month=2026-12",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // 3. Simulate synced Google ICS events (idempotent upsert twice).
    let user_id: i64 = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let conn_id = sqlx::query(
        "INSERT INTO calendar_connections (user_id, provider, label, ics_url, created_at, updated_at)
         VALUES (?, 'ics', 'Google Personal', 'https://example.com/basic.ics', '2026-12-07T00:00:00Z', '2026-12-07T00:00:00Z')",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
UID:gcal-sync-1
SUMMARY:Google Synced Seminar
DTSTART:20261214T100000Z
DTEND:20261214T110000Z
END:VEVENT
END:VCALENDAR";
    let parsed = parse_ics_events(ics, "Europe/Istanbul");
    upsert_synced_events(&pool, user_id, conn_id, "ics", &parsed)
        .await
        .unwrap();
    upsert_synced_events(&pool, user_id, conn_id, "ics", &parsed)
        .await
        .unwrap();

    let synced_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM calendar_events WHERE external_id = 'gcal-sync-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        synced_rows, 1,
        "re-syncing same UID must upsert, not duplicate"
    );

    // 4. Calendar month view renders all three items together.
    let cal_html = body_string(
        app.oneshot(
            Request::builder()
                .uri("/calendar?month=2026-12")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap(),
    )
    .await;
    assert!(cal_html.contains("Submit Paper"));
    assert!(cal_html.contains("Advisor Meeting"));
    assert!(cal_html.contains("Google Synced Seminar"));
}
