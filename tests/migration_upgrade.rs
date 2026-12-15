use std::borrow::Cow;
use std::str::FromStr;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::Row;
use tempfile::TempDir;

use daynode::db::init_pool;
use daynode::domain::search::search_workspace;

#[tokio::test]
async fn incremental_migration_upgrade_preserves_data_and_defaults() {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("daynode.db");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    // Step 1: Initialize an older-version database with only migrations 0001 and 0002.
    let full_migrator = sqlx::migrate!("./migrations");
    assert!(
        full_migrator.migrations.len() >= 6,
        "expected at least 6 migrations"
    );

    let initial_migrations: Vec<_> = full_migrator.migrations.iter().take(2).cloned().collect();
    let partial_migrator = Migrator {
        migrations: Cow::Owned(initial_migrations),
        ignore_missing: false,
        locking: true,
        no_tx: false,
    };

    let opts = SqliteConnectOptions::from_str(&db_url)
        .expect("parse sqlite url")
        .create_if_missing(true)
        .foreign_keys(true);
    let old_pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .expect("connect old db");
    partial_migrator
        .run(&old_pool)
        .await
        .expect("run initial 2 migrations");

    // Step 2: Insert pre-upgrade rows using only columns from 0001_initial_schema.
    let now = "2026-12-01T10:00:00Z";
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, created_at, updated_at)
         VALUES ('metehan', 'dummy_hash', ?, ?) RETURNING id",
    )
    .bind(now)
    .bind(now)
    .fetch_one(&old_pool)
    .await
    .expect("insert user");

    let project_id: i64 = sqlx::query_scalar(
        "INSERT INTO projects (user_id, name, description, created_at, updated_at)
         VALUES (?, 'EVNODE Homelab', 'Legacy schema project', ?, ?) RETURNING id",
    )
    .bind(user_id)
    .bind(now)
    .bind(now)
    .fetch_one(&old_pool)
    .await
    .expect("insert project");

    sqlx::query(
        "INSERT INTO tasks (user_id, project_id, title, description_md, created_at, updated_at)
         VALUES (?, ?, 'Verify migration survival', 'Upgrade test payload', ?, ?)",
    )
    .bind(user_id)
    .bind(project_id)
    .bind(now)
    .bind(now)
    .execute(&old_pool)
    .await
    .expect("insert task");

    sqlx::query(
        "INSERT INTO notes (user_id, project_id, title, content_md, created_at, updated_at)
         VALUES (?, ?, 'Pre-upgrade note', 'Keep this markdown content safe', ?, ?)",
    )
    .bind(user_id)
    .bind(project_id)
    .bind(now)
    .bind(now)
    .execute(&old_pool)
    .await
    .expect("insert note");

    old_pool.close().await;

    // Step 3: Upgrade to the latest schema through Daynode's real init_pool().
    let upgraded_pool = init_pool(&db_url).await.expect("upgrade via init_pool");

    let applied_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&upgraded_pool)
            .await
            .expect("count migrations");
    assert_eq!(
        applied_count as usize,
        full_migrator.migrations.len(),
        "all migrations should be applied"
    );

    // Verify 0003_project_priority default applied to existing row.
    let project_row = sqlx::query("SELECT name, priority FROM projects WHERE id = ?")
        .bind(project_id)
        .fetch_one(&upgraded_pool)
        .await
        .expect("fetch upgraded project");
    assert_eq!(project_row.get::<String, _>("name"), "EVNODE Homelab");
    assert_eq!(project_row.get::<i64, _>("priority"), 1);

    // Verify 0006_note_sticky_board defaults applied to existing row.
    let note_row = sqlx::query("SELECT title, position, color FROM notes WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(&upgraded_pool)
        .await
        .expect("fetch upgraded note");
    assert_eq!(note_row.get::<String, _>("title"), "Pre-upgrade note");
    assert_eq!(note_row.get::<i64, _>("position"), 0);
    assert_eq!(note_row.get::<String, _>("color"), "yellow");

    // Verify FTS5 search still indexes pre-upgrade task & note.
    let task_hits = search_workspace(&upgraded_pool, user_id, "survival")
        .await
        .expect("search task");
    assert_eq!(task_hits.tasks.len(), 1);
    assert_eq!(task_hits.tasks[0].title, "Verify migration survival");

    let note_hits = search_workspace(&upgraded_pool, user_id, "markdown")
        .await
        .expect("search note");
    assert_eq!(note_hits.notes.len(), 1);
    assert_eq!(note_hits.notes[0].title, "Pre-upgrade note");

    upgraded_pool.close().await;

    // Step 4: Verify re-running init_pool() on an already-upgraded DB is idempotent.
    let reinit_pool = init_pool(&db_url)
        .await
        .expect("idempotent re-init should succeed");
    let count_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&reinit_pool)
            .await
            .expect("count migrations after re-init");
    assert_eq!(count_after, applied_count);
    reinit_pool.close().await;
}

#[tokio::test]
async fn sqlite_vacuum_into_backup_and_restore_round_trip() {
    let dir = TempDir::new().expect("tempdir");
    let live_path = dir.path().join("live.db");
    let backup_path = dir.path().join("backup.db");
    let live_url = format!("sqlite://{}?mode=rwc", live_path.display());

    let live_pool = init_pool(&live_url).await.expect("init live db");
    let now = "2026-12-15T12:00:00Z";

    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, created_at, updated_at)
         VALUES ('backup_tester', 'dummy_hash', ?, ?) RETURNING id",
    )
    .bind(now)
    .bind(now)
    .fetch_one(&live_pool)
    .await
    .expect("insert user");

    sqlx::query(
        "INSERT INTO tasks (user_id, title, description_md, created_at, updated_at)
         VALUES (?, 'Backup roundtrip task', 'Wal-safe snapshot', ?, ?)",
    )
    .bind(user_id)
    .bind(now)
    .bind(now)
    .execute(&live_pool)
    .await
    .expect("insert task");

    // Create WAL-safe online backup while live_pool is still open.
    let vacuum_sql = format!("VACUUM INTO '{}'", backup_path.display());
    sqlx::query(&vacuum_sql)
        .execute(&live_pool)
        .await
        .expect("VACUUM INTO backup");
    live_pool.close().await;

    // Open restored backup and verify integrity + data + FTS5.
    let backup_url = format!("sqlite://{}?mode=rwc", backup_path.display());
    let restored_pool = init_pool(&backup_url).await.expect("open restored backup");

    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check;")
        .fetch_one(&restored_pool)
        .await
        .expect("integrity check");
    assert_eq!(integrity, "ok");

    let hits = search_workspace(&restored_pool, user_id, "roundtrip")
        .await
        .expect("search restored backup");
    assert_eq!(hits.tasks.len(), 1);
    assert_eq!(hits.tasks[0].title, "Backup roundtrip task");

    restored_pool.close().await;
}
