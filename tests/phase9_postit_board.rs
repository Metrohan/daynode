use axum::body::Body;
use axum::http::header::{ACCEPT, CONTENT_TYPE, COOKIE, SET_COOKIE};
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
async fn postit_colors_reorder_persistence_and_drag_drop_to_project() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;

    // Create a target project.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/projects")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("name=Homelab&priority=3"))
                .unwrap(),
        )
        .await
        .unwrap();
    let project_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'Homelab'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Create 3 colored Post-its.
    for (title, color) in [
        ("Postit Alpha", "yellow"),
        ("Postit Beta", "mint"),
        ("Postit Gamma", "lavender"),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/notes")
                    .header(COOKIE, &cookie)
                    .header("x-csrf-token", &csrf)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!(
                        "title={title}&color={color}&return_to=/"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    }

    let id_alpha: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Postit Alpha'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let id_beta: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Postit Beta'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let id_gamma: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Postit Gamma'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Reorder without CSRF must fail with 403.
    let bad_reorder = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes/reorder")
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"note_ids":[{id_beta},{id_alpha},{id_gamma}]}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_reorder.status(), StatusCode::FORBIDDEN);

    // Reorder with valid CSRF: Beta -> Alpha -> Gamma.
    let ok_reorder = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes/reorder")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"note_ids":[{id_beta},{id_alpha},{id_gamma}]}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_reorder.status(), StatusCode::OK);

    // Verify Home board renders in the exact persisted order + pastel classes.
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
    assert!(home_html.contains("postit-mint"));
    assert!(home_html.contains("postit-lavender"));
    let pos_beta = home_html.find("Postit Beta").unwrap();
    let pos_alpha = home_html.find("Postit Alpha").unwrap();
    let pos_gamma = home_html.find("Postit Gamma").unwrap();
    assert!(pos_beta < pos_alpha && pos_alpha < pos_gamma);

    // Simulate drag-and-drop of "Postit Beta" onto Homelab project card (JSON mode).
    let drop_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{id_beta}/assign-project"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(ACCEPT, "application/json")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("project_id={project_id}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(drop_resp.status(), StatusCode::OK);
    let drop_json: Value = serde_json::from_str(&body_string(drop_resp).await).unwrap();
    assert_eq!(drop_json["ok"], true);
    assert_eq!(drop_json["project_id"], project_id);

    // Opening Homelab Project Hub shows "Postit Beta".
    let hub_html = body_string(
        app.oneshot(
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
    assert!(hub_html.contains("Postit Beta"));
}

#[tokio::test]
async fn home_focus_strip_pwa_share_target_and_postit_convert_to_task() {
    let (app, pool, cookie, csrf) = setup_authed_app().await;
    let today = daynode::domain::time::today_str_in_tz("Europe/Istanbul");

    // 1. Create project + timeline block for today -> appears in Home Focus Strip.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/projects")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("name=GoSellerGo&priority=3"))
                .unwrap(),
        )
        .await
        .unwrap();
    let project_id: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'GoSellerGo'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/timeline/blocks")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "project_id={project_id}&block_date={today}&start_time=09:30&end_time=12:00&title=Repricer+Sprint"
                )))
                .unwrap(),
        )
        .await
        .unwrap();

    // 2. PWA share_target (/share) pre-fills Quick Post-it composer + renders Today's Focus Strip.
    let share_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share?title=Shared+Link&url=https://example.com/post")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(share_resp.status(), StatusCode::OK);
    let share_html = body_string(share_resp).await;
    assert!(share_html.contains("Today's Timeline"));
    assert!(share_html.contains("Repricer Sprint"));
    assert!(share_html.contains("Shared Link"));
    assert!(share_html.contains("https://example.com/post"));

    // 3. Convert Post-it to task from Home with return_to=/.
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/notes")
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Actionable+Postit&return_to=/"))
                .unwrap(),
        )
        .await
        .unwrap();
    let note_id: i64 = sqlx::query_scalar("SELECT id FROM notes WHERE title = 'Actionable Postit'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let convert_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/notes/{note_id}/convert-to-task"))
                .header(COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("return_to=/"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(convert_resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        convert_resp
            .headers()
            .get(axum::http::header::LOCATION)
            .unwrap(),
        "/"
    );

    let created_tasks: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE title = 'Actionable Postit'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(created_tasks, 1);

    // 4. manifest.json declares share_target.
    let manifest_resp = app
        .oneshot(
            Request::builder()
                .uri("/manifest.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let manifest = body_string(manifest_resp).await;
    assert!(manifest.contains(r#""share_target""#));
}
