use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use sqlx::Row;
use tempfile::tempdir;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;
use daynode::domain::portability::import_workspace_json;

async fn setup_authed_app(db_url: &str) -> (axum::Router, sqlx::SqlitePool, String, String) {
    let pool = init_pool(db_url).await.expect("init sqlite pool");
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

async fn body_bytes(resp: axum::response::Response) -> Vec<u8> {
    resp.into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

async fn body_string(resp: axum::response::Response) -> String {
    String::from_utf8(body_bytes(resp).await).unwrap()
}

#[tokio::test]
async fn recurring_task_completion_spawns_next_occurrence_with_reset_subtasks() {
    let (app, pool, cookie, csrf) = setup_authed_app("sqlite::memory:").await;

    // Create task due 2026-12-07.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/tasks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Weekly+Backup+Check&due_date=2026-12-07"))
                .unwrap(),
        )
        .await
        .unwrap();

    let task_id: i64 =
        sqlx::query_scalar("SELECT id FROM tasks WHERE title = 'Weekly Backup Check'")
            .fetch_one(&pool)
            .await
            .unwrap();

    // Configure weekly recurrence + tag.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/tasks/{task_id}/update"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=Weekly+Backup+Check&due_date=2026-12-07&priority=2&tags_csv=homelab&recurrence_frequency=weekly&recurrence_interval=1",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // Add a completed subtask to the original task.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/tasks/{task_id}/subtasks"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Verify+checksum"))
                .unwrap(),
        )
        .await
        .unwrap();

    let sub_id: i64 = sqlx::query_scalar("SELECT id FROM subtasks WHERE task_id = ?")
        .bind(task_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/subtasks/{sub_id}/toggle"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();

    // Complete the recurring task.
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/tasks/{task_id}/toggle"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // Original task is completed; a second open occurrence due 2026-12-14 was spawned.
    let rows = sqlx::query("SELECT id, due_date, is_completed FROM tasks ORDER BY id ASC")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].try_get::<i64, _>("is_completed").unwrap(), 1);
    assert_eq!(rows[1].try_get::<i64, _>("is_completed").unwrap(), 0);
    assert_eq!(
        rows[1]
            .try_get::<Option<String>, _>("due_date")
            .unwrap()
            .as_deref(),
        Some("2026-12-14")
    );

    let next_id: i64 = rows[1].try_get("id").unwrap();
    let next_sub_done: i64 =
        sqlx::query_scalar("SELECT is_completed FROM subtasks WHERE task_id = ?")
            .bind(next_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        next_sub_done, 0,
        "subtasks on spawned occurrence must be reset"
    );
}

#[tokio::test]
async fn sqlite_vacuum_backup_and_workspace_export_import_roundtrip() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("daynode.db");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let (app, pool, cookie, csrf) = setup_authed_app(&db_url).await;

    // Seed project, task, note, and link.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/projects")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("name=Academic&color=%2310b981"))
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
                    "title=Thesis+Outline&content_md=Chapter+1&tags_csv=research",
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    let note_id: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Thesis Outline'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let _ = app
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

    // 1. Download WAL-safe SQLite backup via VACUUM INTO and verify integrity.
    let backup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/settings/backup/sqlite")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(backup_resp.status(), StatusCode::OK);
    let backup_bytes = body_bytes(backup_resp).await;
    assert!(backup_bytes.starts_with(b"SQLite format 3\0"));

    let restored_path = dir.path().join("restored.db");
    std::fs::write(&restored_path, &backup_bytes).unwrap();
    let restored_pool = init_pool(&format!("sqlite://{}", restored_path.display()))
        .await
        .unwrap();
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&restored_pool)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    let restored_notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes")
        .fetch_one(&restored_pool)
        .await
        .unwrap();
    assert_eq!(restored_notes, 1);

    // 2. Tasks CSV export.
    let csv_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/settings/export/tasks.csv")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(csv_resp.status(), StatusCode::OK);
    let csv = body_string(csv_resp).await;
    assert!(csv.contains("Thesis Outline"));

    // 3. Full workspace JSON export -> import into a fresh in-memory database.
    let ws_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/settings/export/workspace.json")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ws_resp.status(), StatusCode::OK);
    let ws_json = body_string(ws_resp).await;

    let (_, fresh_pool, _, _) = setup_authed_app("sqlite::memory:").await;
    let fresh_user_id: i64 = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_one(&fresh_pool)
        .await
        .unwrap();
    let summary = import_workspace_json(&fresh_pool, fresh_user_id, &ws_json)
        .await
        .unwrap();
    assert_eq!(summary.projects, 1);
    assert_eq!(summary.tasks, 1);
    assert_eq!(summary.notes, 1);

    let links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task_notes")
        .fetch_one(&fresh_pool)
        .await
        .unwrap();
    assert_eq!(links, 1);

    // 4. Preferences update persists timezone & theme.
    let pref_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/settings/preferences")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("timezone=UTC&theme=dark"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pref_resp.status(), StatusCode::SEE_OTHER);

    let (tz, theme): (String, String) = sqlx::query_as("SELECT timezone, theme FROM users LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tz, "UTC");
    assert_eq!(theme, "dark");
}
