use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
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
async fn api_v1_bearer_token_lifecycle_and_agent_workflows() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // 1. Missing Bearer token -> 401 JSON.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 2. Create API token from Settings UI.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/settings/tokens")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("name=MetoOS+Agent"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let settings_html = body_string(resp).await;
    let marker = "<strong>New token (copy now):</strong> <code>";
    let start = settings_html
        .find(marker)
        .expect("raw token displayed once")
        + marker.len();
    let end = settings_html[start..].find("</code>").unwrap() + start;
    let raw_token = settings_html[start..end].to_string();
    assert!(raw_token.starts_with("dn_"));

    let bearer = format!("Bearer {raw_token}");

    // 3. Verify /api/v1/me.
    let me_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/me")
                .header(AUTHORIZATION, &bearer)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_resp.status(), StatusCode::OK);
    let me_json: Value = serde_json::from_str(&body_string(me_resp).await).unwrap();
    assert_eq!(me_json["username"], "meto");

    // 4. Create project via API.
    let proj_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/projects")
                .header(AUTHORIZATION, &bearer)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r##"{"name":"Second Brain","priority":3,"color":"#2563eb"}"##,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(proj_resp.status(), StatusCode::CREATED);
    let proj_json: Value = serde_json::from_str(&body_string(proj_resp).await).unwrap();
    let project_id = proj_json["id"].as_i64().unwrap();

    // 5. Create unassigned quick note, then assign it to the project via PATCH.
    let note_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/notes")
                .header(AUTHORIZATION, &bearer)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"title":"Agent Sync Note","content_md":"Mirrored from MetoOS","tags":["metoos"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(note_resp.status(), StatusCode::CREATED);
    let note_id = serde_json::from_str::<Value>(&body_string(note_resp).await).unwrap()["id"]
        .as_i64()
        .unwrap();

    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/notes/{note_id}"))
                .header(AUTHORIZATION, &bearer)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"project_id":{project_id}}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);

    // 6. Create task & timeline block, then search via API.
    let task_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/tasks")
                .header(AUTHORIZATION, &bearer)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"title":"Sync MetoOS task","project_id":{project_id},"due_date":"2026-12-08","priority":2}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(task_resp.status(), StatusCode::CREATED);

    let block_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/timeline/blocks")
                .header(AUTHORIZATION, &bearer)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"project_id":{project_id},"block_date":"2026-12-08","start_time":"10:00","end_time":"12:00","title":"Build bridge"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(block_resp.status(), StatusCode::CREATED);

    let search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/search?q=MetoOS")
                .header(AUTHORIZATION, &bearer)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_resp.status(), StatusCode::OK);
    let search_json: Value = serde_json::from_str(&body_string(search_resp).await).unwrap();
    assert_eq!(search_json["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(search_json["notes"].as_array().unwrap().len(), 1);

    // 7. Revoke token and verify immediate 401 rejection.
    let token_id: i64 = sqlx::query_scalar("SELECT id FROM api_tokens LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let revoke_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/settings/tokens/{token_id}/revoke"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(revoke_resp.status(), StatusCode::SEE_OTHER);

    let after_revoke = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/me")
                .header(AUTHORIZATION, &bearer)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_revoke.status(), StatusCode::UNAUTHORIZED);
}
