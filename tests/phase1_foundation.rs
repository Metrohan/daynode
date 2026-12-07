use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, LOCATION, SET_COOKIE};
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use daynode::app::{build_router, AppState};
use daynode::config::Config;
use daynode::db::init_pool;

async fn test_app() -> (axum::Router, sqlx::SqlitePool) {
    let pool = init_pool("sqlite::memory:")
        .await
        .expect("init in-memory sqlite pool");
    let router = build_router(AppState::new(pool.clone(), Config::test_default()));
    (router, pool)
}

fn extract_cookie_pair(resp: &axum::response::Response) -> Option<String> {
    resp.headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .map(str::to_string)
}

fn extract_csrf_from_html(html: &str) -> Option<String> {
    let marker = r#"<meta name="csrf-token" content=""#;
    let start = html.find(marker)? + marker.len();
    let end = html[start..].find('"')? + start;
    Some(html[start..end].to_string())
}

#[tokio::test]
async fn healthz_and_security_headers() {
    let (app, _) = test_app().await;

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get("x-frame-options")
            .and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert!(resp.headers().contains_key("content-security-policy"));

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(body.contains(r#""status":"ok""#));
}

#[tokio::test]
async fn migrations_enforce_foreign_keys_and_sync_fts5() {
    let (_, pool) = test_app().await;

    // Foreign keys must be active: inserting a task for a nonexistent user must fail.
    let fk_err = sqlx::query(
        "INSERT INTO tasks (user_id, title, created_at, updated_at)
         VALUES (999, 'orphan', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(
        fk_err.is_err(),
        "foreign key constraint should reject orphan task"
    );

    // Insert a valid user, task, and note and confirm FTS5 triggers index them.
    let user_id = sqlx::query(
        "INSERT INTO users (username, password_hash, timezone, theme, created_at, updated_at)
         VALUES ('meto', 'hash', 'Europe/Istanbul', 'system', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    sqlx::query(
        "INSERT INTO tasks (user_id, title, description_md, created_at, updated_at)
         VALUES (?, 'Deploy Daynode to EVNODE', 'Verify x86-64 baseline binary', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO notes (user_id, title, content_md, created_at, updated_at)
         VALUES (?, 'Homelab Networking', 'NetBird mesh configuration notes', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let task_hits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tasks_fts WHERE tasks_fts MATCH 'EVNODE'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(task_hits, 1);

    let note_hits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM notes_fts WHERE notes_fts MATCH 'NetBird'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(note_hits, 1);
}

#[tokio::test]
async fn setup_locks_after_first_user_and_auth_csrf_logout_work() {
    let (app, _) = test_app().await;

    // 1. Unauthenticated /today redirects to /setup when no user exists.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/today")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/setup");

    // 2. Complete initial setup.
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
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/today");

    let set_cookie = resp.headers().get(SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    let cookie = extract_cookie_pair(&resp).expect("session cookie");

    // 3. /setup is now locked and redirects to /login.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/setup")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/login");

    // 4. Authenticated /today renders workspace and includes CSRF token.
    let resp = app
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
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let html = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(html.contains("Daynode"));
    let csrf = extract_csrf_from_html(&html).expect("csrf token meta tag");

    // 5. Logout without CSRF token is rejected with 403.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/logout")
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 6. Logout with valid CSRF token succeeds and invalidates session.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/logout")
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("csrf_token={csrf}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/login");

    // 7. Old session cookie is now rejected and redirected to /login.
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/today")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/login");
}

#[tokio::test]
async fn login_rate_limiting_blocks_brute_force() {
    let (app, _) = test_app().await;

    // Create initial user.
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

    // 5 failed login attempts from the same IP.
    for _ in 0..5 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/login")
                    .header("x-forwarded-for", "10.0.0.5")
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from("username=meto&password=wrongpassword"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // 6th attempt is rate-limited with 429 even before checking password.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login")
                .header("x-forwarded-for", "10.0.0.5")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("username=meto&password=strongpassword123"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

    // Valid login from a different IP still succeeds.
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login")
                .header("x-forwarded-for", "10.0.0.9")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("username=meto&password=strongpassword123"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(LOCATION).unwrap(), "/today");
    assert!(extract_cookie_pair(&resp).is_some());
}
