use chrono::Utc;
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};

use crate::domain::markdown::render_safe_markdown;
use crate::domain::search::build_fts_query;
use crate::domain::tag::{get_tags_for_note, parse_tag_csv, sync_note_tags, sync_task_tags};
use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct NoteCard {
    pub id: i64,
    pub title: String,
    pub excerpt: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub project_color: Option<String>,
    pub color: String,
    pub position: i64,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub updated_at: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LinkedTaskRef {
    pub id: i64,
    pub title: String,
    pub is_completed: bool,
}

#[derive(Debug, Clone)]
pub struct LinkedNoteRef {
    pub id: i64,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct NoteDetail {
    pub id: i64,
    pub title: String,
    pub content_md: String,
    pub content_html: String,
    pub project_id: Option<i64>,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
    pub tags_csv: String,
    pub linked_tasks: Vec<LinkedTaskRef>,
}

#[derive(Debug, Default)]
pub struct NoteFilter {
    pub archived: bool,
    pub unassigned_only: bool,
    pub project_id: Option<i64>,
    pub tag: Option<String>,
    pub query: Option<String>,
}

#[derive(Debug)]
pub struct NoteSaveInput {
    pub title: String,
    pub content_md: String,
    pub project_id: Option<i64>,
    pub tags_csv: String,
}

pub fn normalize_postit_color(input: Option<&str>) -> &'static str {
    match input.map(str::trim) {
        Some("mint") => "mint",
        Some("sky") => "sky",
        Some("peach") => "peach",
        Some("lavender") => "lavender",
        _ => "yellow",
    }
}

pub async fn list_notes(
    pool: &SqlitePool,
    user_id: i64,
    filter: &NoteFilter,
) -> Result<Vec<NoteCard>, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT n.id, n.title, n.content_md, n.project_id,
                p.name AS project_name, p.color AS project_color,
                n.color, n.position,
                n.is_pinned, n.is_archived, n.updated_at
         FROM notes n
         LEFT JOIN projects p ON p.id = n.project_id AND p.user_id = n.user_id
         WHERE n.user_id = ",
    );
    qb.push_bind(user_id);
    qb.push(" AND n.is_archived = ");
    qb.push_bind(if filter.archived { 1 } else { 0 });

    if filter.unassigned_only {
        qb.push(" AND n.project_id IS NULL");
    } else if let Some(pid) = filter.project_id {
        qb.push(" AND n.project_id = ");
        qb.push_bind(pid);
    }

    if let Some(tag_name) = filter
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        qb.push(
            " AND EXISTS (
                SELECT 1 FROM note_tags nt
                INNER JOIN tags t ON t.id = nt.tag_id
                WHERE nt.note_id = n.id AND t.user_id = ",
        );
        qb.push_bind(user_id);
        qb.push(" AND t.name = ");
        qb.push_bind(tag_name.to_ascii_lowercase());
        qb.push(")");
    }

    if let Some(fts) = filter.query.as_deref().and_then(build_fts_query) {
        qb.push(" AND n.id IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ");
        qb.push_bind(fts);
        qb.push(")");
    }

    qb.push(" ORDER BY n.is_pinned DESC, n.position ASC, n.updated_at DESC LIMIT 200");

    let rows = qb.build().fetch_all(pool).await?;
    let mut cards = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let content: String = row.try_get("content_md")?;
        let tags = get_tags_for_note(pool, id).await?;
        cards.push(NoteCard {
            id,
            title: row.try_get("title")?,
            excerpt: make_excerpt(&content, 160),
            project_id: row.try_get("project_id")?,
            project_name: row.try_get("project_name")?,
            project_color: row.try_get("project_color")?,
            color: row.try_get("color")?,
            position: row.try_get("position")?,
            is_pinned: row.try_get::<i64, _>("is_pinned")? != 0,
            is_archived: row.try_get::<i64, _>("is_archived")? != 0,
            updated_at: row.try_get("updated_at")?,
            tags,
        });
    }

    Ok(cards)
}

pub async fn get_note_detail(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
) -> Result<Option<NoteDetail>, AppError> {
    let row = sqlx::query(
        "SELECT id, title, content_md, project_id, is_pinned, is_archived, created_at, updated_at
         FROM notes
         WHERE id = ? AND user_id = ?",
    )
    .bind(note_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let content_md: String = row.try_get("content_md")?;
    let content_html = render_safe_markdown(&content_md);
    let tags = get_tags_for_note(pool, note_id).await?;
    let tags_csv = tags.join(", ");
    let linked_tasks = list_linked_tasks_for_note(pool, user_id, note_id).await?;

    Ok(Some(NoteDetail {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        content_md,
        content_html,
        project_id: row.try_get("project_id")?,
        is_pinned: row.try_get::<i64, _>("is_pinned")? != 0,
        is_archived: row.try_get::<i64, _>("is_archived")? != 0,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        tags,
        tags_csv,
        linked_tasks,
    }))
}

pub async fn create_note_with_color(
    pool: &SqlitePool,
    user_id: i64,
    input: NoteSaveInput,
    color: Option<&str>,
) -> Result<i64, AppError> {
    let title = normalize_note_title(&input.title);
    let project_id = verify_project_opt(pool, user_id, input.project_id).await?;
    let postit_color = normalize_postit_color(color);
    let now = Utc::now().to_rfc3339();

    let min_pos: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MIN(position), 1) FROM notes WHERE user_id = ? AND is_archived = 0",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    let next_pos = min_pos - 1;

    let res = sqlx::query(
        "INSERT INTO notes (user_id, project_id, title, content_md, color, position, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(project_id)
    .bind(&title)
    .bind(&input.content_md)
    .bind(postit_color)
    .bind(next_pos)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    let note_id = res.last_insert_rowid();
    let tags = parse_tag_csv(&input.tags_csv);
    if !tags.is_empty() {
        sync_note_tags(pool, user_id, note_id, &tags).await?;
    }

    Ok(note_id)
}

pub async fn create_note(
    pool: &SqlitePool,
    user_id: i64,
    input: NoteSaveInput,
) -> Result<i64, AppError> {
    create_note_with_color(pool, user_id, input, None).await
}

pub async fn reorder_notes(
    pool: &SqlitePool,
    user_id: i64,
    note_ids: &[i64],
) -> Result<(), AppError> {
    if note_ids.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    for (idx, &note_id) in note_ids.iter().enumerate() {
        sqlx::query("UPDATE notes SET position = ? WHERE id = ? AND user_id = ?")
            .bind(idx as i64)
            .bind(note_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn set_note_color(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
    color: &str,
) -> Result<(), AppError> {
    let clean = normalize_postit_color(Some(color));
    let now = Utc::now().to_rfc3339();
    let res =
        sqlx::query("UPDATE notes SET color = ?, updated_at = ? WHERE id = ? AND user_id = ?")
            .bind(clean)
            .bind(&now)
            .bind(note_id)
            .bind(user_id)
            .execute(pool)
            .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn update_note(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
    input: NoteSaveInput,
) -> Result<String, AppError> {
    let title = normalize_note_title(&input.title);
    let project_id = verify_project_opt(pool, user_id, input.project_id).await?;
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "UPDATE notes
         SET title = ?, content_md = ?, project_id = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&title)
    .bind(&input.content_md)
    .bind(project_id)
    .bind(&now)
    .bind(note_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    let tags = parse_tag_csv(&input.tags_csv);
    sync_note_tags(pool, user_id, note_id, &tags).await?;

    Ok(now)
}

pub async fn assign_note_project(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
    project_id: Option<i64>,
) -> Result<(), AppError> {
    let verified = verify_project_opt(pool, user_id, project_id).await?;
    let now = Utc::now().to_rfc3339();
    let res =
        sqlx::query("UPDATE notes SET project_id = ?, updated_at = ? WHERE id = ? AND user_id = ?")
            .bind(verified)
            .bind(&now)
            .bind(note_id)
            .bind(user_id)
            .execute(pool)
            .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn toggle_pin_note(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE notes
         SET is_pinned = CASE WHEN is_pinned = 0 THEN 1 ELSE 0 END,
             updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&now)
    .bind(note_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn toggle_archive_note(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE notes
         SET is_archived = CASE WHEN is_archived = 0 THEN 1 ELSE 0 END,
             is_pinned = CASE WHEN is_archived = 0 THEN 0 ELSE is_pinned END,
             updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&now)
    .bind(note_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn delete_note(pool: &SqlitePool, user_id: i64, note_id: i64) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM notes WHERE id = ? AND user_id = ?")
        .bind(note_id)
        .bind(user_id)
        .execute(pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn link_task_note(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    note_id: i64,
) -> Result<(), AppError> {
    let task_ok: Option<i64> =
        sqlx::query_scalar("SELECT id FROM tasks WHERE id = ? AND user_id = ?")
            .bind(task_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    let note_ok: Option<i64> =
        sqlx::query_scalar("SELECT id FROM notes WHERE id = ? AND user_id = ?")
            .bind(note_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;

    if task_ok.is_none() || note_ok.is_none() {
        return Err(AppError::NotFound);
    }

    sqlx::query("INSERT OR IGNORE INTO task_notes (task_id, note_id) VALUES (?, ?)")
        .bind(task_id)
        .bind(note_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn unlink_task_note(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    note_id: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM task_notes
         WHERE task_id = ? AND note_id = ?
           AND EXISTS (SELECT 1 FROM notes WHERE id = ? AND user_id = ?)",
    )
    .bind(task_id)
    .bind(note_id)
    .bind(note_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_linked_tasks_for_note(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
) -> Result<Vec<LinkedTaskRef>, AppError> {
    let rows = sqlx::query(
        "SELECT t.id, t.title, t.is_completed
         FROM tasks t
         INNER JOIN task_notes tn ON tn.task_id = t.id
         WHERE tn.note_id = ? AND t.user_id = ?
         ORDER BY t.is_completed ASC, t.id DESC",
    )
    .bind(note_id)
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(LinkedTaskRef {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            is_completed: row.try_get::<i64, _>("is_completed")? != 0,
        });
    }
    Ok(items)
}

pub async fn list_linked_notes_for_task(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
) -> Result<Vec<LinkedNoteRef>, AppError> {
    let rows = sqlx::query(
        "SELECT n.id, n.title
         FROM notes n
         INNER JOIN task_notes tn ON tn.note_id = n.id
         WHERE tn.task_id = ? AND n.user_id = ?
         ORDER BY n.updated_at DESC",
    )
    .bind(task_id)
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(LinkedNoteRef {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
        });
    }
    Ok(items)
}

/// Convert a note into a new task (preserving title, Markdown content, project, and tags)
/// and link the new task back to the originating note.
pub async fn convert_note_to_task(
    pool: &SqlitePool,
    user_id: i64,
    note_id: i64,
) -> Result<i64, AppError> {
    let Some(note) = get_note_detail(pool, user_id, note_id).await? else {
        return Err(AppError::NotFound);
    };

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO tasks (user_id, project_id, title, description_md, priority, created_at, updated_at)
         VALUES (?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(user_id)
    .bind(note.project_id)
    .bind(&note.title)
    .bind(&note.content_md)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    let task_id = res.last_insert_rowid();
    if !note.tags.is_empty() {
        sync_task_tags(pool, user_id, task_id, &note.tags).await?;
    }
    link_task_note(pool, user_id, task_id, note_id).await?;

    Ok(task_id)
}

/// Export a note as standard portable Markdown with YAML frontmatter.
pub fn export_note_markdown(note: &NoteDetail) -> (String, String) {
    let slug = slugify(&note.title);
    let filename = format!("{slug}.md");

    let mut out = String::with_capacity(note.content_md.len() + 128);
    out.push_str("---\n");
    out.push_str(&format!("title: \"{}\"\n", note.title.replace('"', "\\\"")));
    if !note.tags.is_empty() {
        out.push_str(&format!("tags: [{}]\n", note.tags.join(", ")));
    }
    out.push_str(&format!("updated_at: {}\n", note.updated_at));
    out.push_str("---\n\n");
    out.push_str(&format!("# {}\n\n", note.title));
    out.push_str(&note.content_md);
    if !out.ends_with('\n') {
        out.push('\n');
    }

    (filename, out)
}

fn normalize_note_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Untitled note".to_string()
    } else if trimmed.chars().count() > 200 {
        trimmed.chars().take(200).collect()
    } else {
        trimmed.to_string()
    }
}

fn make_excerpt(md: &str, max_chars: usize) -> String {
    let collapsed = md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut s: String = collapsed.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for c in input.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "note".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

async fn verify_project_opt(
    pool: &SqlitePool,
    user_id: i64,
    project_id: Option<i64>,
) -> Result<Option<i64>, AppError> {
    let Some(pid) = project_id.filter(|&id| id > 0) else {
        return Ok(None);
    };
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM projects WHERE id = ? AND user_id = ?")
            .bind(pid)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    if exists.is_some() {
        Ok(Some(pid))
    } else {
        Err(AppError::BadRequest(
            "Selected project not found.".to_string(),
        ))
    }
}
