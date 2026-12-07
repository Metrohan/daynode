use sqlx::{Row, SqlitePool};

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct TaskSearchHit {
    pub id: i64,
    pub title: String,
    pub due_date: Option<String>,
    pub is_completed: bool,
}

#[derive(Debug, Clone)]
pub struct NoteSearchHit {
    pub id: i64,
    pub title: String,
    pub updated_at: String,
    pub is_archived: bool,
}

#[derive(Debug, Default)]
pub struct SearchResults {
    pub tasks: Vec<TaskSearchHit>,
    pub notes: Vec<NoteSearchHit>,
}

/// Convert arbitrary user text into a safe SQLite FTS5 prefix MATCH expression.
/// Strips FTS5 operators/punctuation so untrusted queries never cause syntax errors.
pub fn build_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .take(12)
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

pub async fn search_workspace(
    pool: &SqlitePool,
    user_id: i64,
    query: &str,
) -> Result<SearchResults, AppError> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(SearchResults::default());
    };

    let task_rows = sqlx::query(
        "SELECT t.id, t.title, t.due_date, t.is_completed
         FROM tasks t
         INNER JOIN tasks_fts f ON f.rowid = t.id
         WHERE t.user_id = ? AND tasks_fts MATCH ?
         ORDER BY bm25(tasks_fts) ASC, t.updated_at DESC
         LIMIT 50",
    )
    .bind(user_id)
    .bind(&fts_query)
    .fetch_all(pool)
    .await?;

    let mut tasks = Vec::with_capacity(task_rows.len());
    for row in task_rows {
        tasks.push(TaskSearchHit {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            due_date: row.try_get("due_date")?,
            is_completed: row.try_get::<i64, _>("is_completed")? != 0,
        });
    }

    let note_rows = sqlx::query(
        "SELECT n.id, n.title, n.updated_at, n.is_archived
         FROM notes n
         INNER JOIN notes_fts f ON f.rowid = n.id
         WHERE n.user_id = ? AND notes_fts MATCH ?
         ORDER BY bm25(notes_fts) ASC, n.updated_at DESC
         LIMIT 50",
    )
    .bind(user_id)
    .bind(&fts_query)
    .fetch_all(pool)
    .await?;

    let mut notes = Vec::with_capacity(note_rows.len());
    for row in note_rows {
        notes.push(NoteSearchHit {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            updated_at: row.try_get("updated_at")?,
            is_archived: row.try_get::<i64, _>("is_archived")? != 0,
        });
    }

    Ok(SearchResults { tasks, notes })
}
