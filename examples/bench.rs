use std::time::Instant;

use chrono::Utc;
use tempfile::tempdir;

use daynode::db::init_pool;
use daynode::domain::markdown::render_safe_markdown;
use daynode::domain::search::search_workspace;
use daynode::domain::task::{
    create_task, list_tasks, CreateTaskInput, TaskFilter, TaskSort, TaskView,
};

fn current_rss_mb() -> f64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let db_path = dir.path().join("bench.db");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let t0 = Instant::now();
    let pool = init_pool(&db_url).await?;
    let startup_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let idle_rss = current_rss_mb();

    let now = Utc::now().to_rfc3339();
    let user_id = sqlx::query(
        "INSERT INTO users (username, password_hash, timezone, theme, created_at, updated_at)
         VALUES ('bench', 'hash', 'Europe/Istanbul', 'system', ?, ?)",
    )
    .bind(&now)
    .bind(&now)
    .execute(&pool)
    .await?
    .last_insert_rowid();

    // Measure single task creation latency (average over 50 sequential inserts).
    let t_create = Instant::now();
    for i in 0..50 {
        create_task(
            &pool,
            user_id,
            CreateTaskInput {
                title: format!("Single create task {i}"),
                description_md: "Short markdown **description**".to_string(),
                project_id: None,
                priority: i % 4,
                due_date: Some("2026-12-07".to_string()),
                due_time: None,
            },
        )
        .await?;
    }
    let avg_create_ms = (t_create.elapsed().as_secs_f64() * 1000.0) / 50.0;

    // Seed up to 1,000 tasks in a transaction.
    seed_tasks(&pool, user_id, 950, &now).await?;
    let t_1k_list = Instant::now();
    let _ = list_tasks(
        &pool,
        user_id,
        TaskView::Today,
        "2026-12-07",
        TaskSort::DueDate,
        &TaskFilter::default(),
    )
    .await?;
    let list_1k_ms = t_1k_list.elapsed().as_secs_f64() * 1000.0;

    let t_1k_search = Instant::now();
    let hits_1k = search_workspace(&pool, user_id, "homelab").await?;
    let search_1k_ms = t_1k_search.elapsed().as_secs_f64() * 1000.0;

    // Seed up to 10,000 tasks.
    seed_tasks(&pool, user_id, 9_000, &now).await?;
    let t_10k_list = Instant::now();
    let _ = list_tasks(
        &pool,
        user_id,
        TaskView::Today,
        "2026-12-07",
        TaskSort::DueDate,
        &TaskFilter::default(),
    )
    .await?;
    let list_10k_ms = t_10k_list.elapsed().as_secs_f64() * 1000.0;

    let t_10k_search = Instant::now();
    let hits_10k = search_workspace(&pool, user_id, "homelab").await?;
    let search_10k_ms = t_10k_search.elapsed().as_secs_f64() * 1000.0;

    // Seed 500 large Markdown notes (~4 KB each = ~2 MB total Markdown).
    let large_md = "# Homelab Architecture\n\n- [x] Verify NetBird\n- [ ] Check Beszel\n\n```rust\nfn main() { println!(\"daynode\"); }\n```\n\n".repeat(32);
    let mut tx = pool.begin().await?;
    for i in 0..500 {
        sqlx::query(
            "INSERT INTO notes (user_id, title, content_md, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(format!("Technical Note #{i}"))
        .bind(&large_md)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let t_note_search = Instant::now();
    let note_hits = search_workspace(&pool, user_id, "NetBird").await?;
    let note_search_ms = t_note_search.elapsed().as_secs_f64() * 1000.0;

    let t_md_render = Instant::now();
    let rendered = render_safe_markdown(&large_md);
    let md_render_ms = t_md_render.elapsed().as_secs_f64() * 1000.0;

    let active_rss = current_rss_mb();

    println!("=== Daynode Benchmark Results (Development Machine) ===");
    println!("Startup + migration time:       {startup_ms:.2} ms");
    println!("Idle RSS after startup:         {idle_rss:.2} MB");
    println!("Active RSS after 10k+500 load:  {active_rss:.2} MB");
    println!("Task creation latency (avg):    {avg_create_ms:.2} ms");
    println!("1,000 tasks Today view:         {list_1k_ms:.2} ms");
    println!(
        "1,000 tasks FTS5 search:        {search_1k_ms:.2} ms (hits: {})",
        hits_1k.tasks.len()
    );
    println!("10,000 tasks Today view:        {list_10k_ms:.2} ms");
    println!(
        "10,000 tasks FTS5 search:       {search_10k_ms:.2} ms (hits: {})",
        hits_10k.tasks.len()
    );
    println!(
        "500 large notes FTS5 search:    {note_search_ms:.2} ms (hits: {})",
        note_hits.notes.len()
    );
    println!(
        "Large Markdown render+sanitize: {md_render_ms:.2} ms ({} bytes HTML)",
        rendered.len()
    );

    Ok(())
}

async fn seed_tasks(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    count: usize,
    now: &str,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for i in 0..count {
        let title = if i % 10 == 0 {
            format!("Homelab EVNODE maintenance task #{i}")
        } else {
            format!("Routine task #{i}")
        };
        let due = if i % 5 == 0 {
            Some("2026-12-07")
        } else {
            Some("2026-12-20")
        };
        sqlx::query(
            "INSERT INTO tasks (user_id, title, description_md, priority, due_date, created_at, updated_at)
             VALUES (?, ?, 'Benchmark task body', ?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(&title)
        .bind((i % 4) as i64)
        .bind(due)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
