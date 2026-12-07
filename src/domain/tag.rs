use sqlx::{Row, SqlitePool};

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// Parse a comma-separated tag list into unique, lowercase, trimmed tag names.
pub fn parse_tag_csv(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.split(',') {
        let name = raw.trim().trim_start_matches('#').to_ascii_lowercase();
        if !name.is_empty() && name.len() <= 32 && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub async fn list_tags(pool: &SqlitePool, user_id: i64) -> Result<Vec<Tag>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name, color FROM tags WHERE user_id = ? ORDER BY name COLLATE NOCASE ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut tags = Vec::with_capacity(rows.len());
    for row in rows {
        tags.push(Tag {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            color: row.try_get("color")?,
        });
    }
    Ok(tags)
}

pub async fn get_tags_for_note(pool: &SqlitePool, note_id: i64) -> Result<Vec<String>, AppError> {
    let rows = sqlx::query(
        "SELECT t.name
         FROM tags t
         INNER JOIN note_tags nt ON nt.tag_id = t.id
         WHERE nt.note_id = ?
         ORDER BY t.name COLLATE NOCASE ASC",
    )
    .bind(note_id)
    .fetch_all(pool)
    .await?;

    let mut names = Vec::with_capacity(rows.len());
    for row in rows {
        names.push(row.try_get("name")?);
    }
    Ok(names)
}

pub async fn get_tags_for_task(pool: &SqlitePool, task_id: i64) -> Result<Vec<String>, AppError> {
    let rows = sqlx::query(
        "SELECT t.name
         FROM tags t
         INNER JOIN task_tags tt ON tt.tag_id = t.id
         WHERE tt.task_id = ?
         ORDER BY t.name COLLATE NOCASE ASC",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;

    let mut names = Vec::with_capacity(rows.len());
    for row in rows {
        names.push(row.try_get("name")?);
    }
    Ok(names)
}

pub async fn sync_note_tags(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
    tag_names: &[String],
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM note_tags WHERE note_id = ?")
        .bind(note_id)
        .execute(&mut *tx)
        .await?;

    for name in tag_names {
        let tag_id = ensure_tag_tx(&mut tx, user_id, name).await?;
        sqlx::query("INSERT OR IGNORE INTO note_tags (note_id, tag_id) VALUES (?, ?)")
            .bind(note_id)
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

pub async fn sync_task_tags(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    tag_names: &[String],
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM task_tags WHERE task_id = ?")
        .bind(task_id)
        .execute(&mut *tx)
        .await?;

    for name in tag_names {
        let tag_id = ensure_tag_tx(&mut tx, user_id, name).await?;
        sqlx::query("INSERT OR IGNORE INTO task_tags (task_id, tag_id) VALUES (?, ?)")
            .bind(task_id)
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

async fn ensure_tag_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user_id: i64,
    name: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO tags (user_id, name) VALUES (?, ?)")
        .bind(user_id)
        .bind(name)
        .execute(&mut **tx)
        .await?;

    sqlx::query_scalar("SELECT id FROM tags WHERE user_id = ? AND name = ?")
        .bind(user_id)
        .bind(name)
        .fetch_one(&mut **tx)
        .await
}
