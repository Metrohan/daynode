use std::collections::HashMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::auth::session::generate_random_token;
use crate::domain::tag::{get_tags_for_note, get_tags_for_task, sync_note_tags, sync_task_tags};
use crate::error::AppError;

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkspaceExport {
    pub version: u32,
    pub exported_at: String,
    pub projects: Vec<ExportProject>,
    pub tasks: Vec<ExportTask>,
    pub notes: Vec<ExportNote>,
    pub task_note_links: Vec<(i64, i64)>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportProject {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub color: String,
    pub icon: String,
    pub is_archived: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportSubtask {
    pub title: String,
    pub is_completed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportTask {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub description_md: String,
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub is_completed: bool,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
    pub subtasks: Vec<ExportSubtask>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExportNote {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub content_md: String,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
}

#[derive(Debug)]
pub struct ImportSummary {
    pub projects: usize,
    pub tasks: usize,
    pub notes: usize,
}

/// Create a consistent, WAL-safe SQLite backup using `VACUUM INTO`.
/// Safe to run against a live database without stopping Daynode.
pub async fn create_sqlite_backup_bytes(pool: &SqlitePool) -> Result<Vec<u8>, AppError> {
    let suffix = generate_random_token();
    let temp_path = std::env::temp_dir().join(format!("daynode-backup-{suffix}.db"));
    let path_str = temp_path
        .to_str()
        .ok_or_else(|| AppError::Internal("invalid temp backup path".to_string()))?
        .to_string();

    let result = sqlx::query("VACUUM INTO ?")
        .bind(&path_str)
        .execute(pool)
        .await;

    if let Err(err) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(AppError::Database(err));
    }

    let bytes = std::fs::read(&temp_path)
        .map_err(|e| AppError::Internal(format!("failed reading backup file: {e}")));
    let _ = std::fs::remove_file(&temp_path);
    bytes
}

pub async fn export_workspace(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<WorkspaceExport, AppError> {
    let proj_rows = sqlx::query(
        "SELECT id, name, description, color, icon, is_archived
         FROM projects WHERE user_id = ? ORDER BY id ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut projects = Vec::with_capacity(proj_rows.len());
    for row in proj_rows {
        projects.push(ExportProject {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            color: row.try_get("color")?,
            icon: row.try_get("icon")?,
            is_archived: row.try_get::<i64, _>("is_archived")? != 0,
        });
    }

    let task_rows = sqlx::query(
        "SELECT id, project_id, title, description_md, priority, due_date, due_time,
                is_completed, completed_at, created_at, updated_at
         FROM tasks WHERE user_id = ? ORDER BY id ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut tasks = Vec::with_capacity(task_rows.len());
    for row in task_rows {
        let task_id: i64 = row.try_get("id")?;
        let tags = get_tags_for_task(pool, task_id).await?;
        let sub_rows = sqlx::query(
            "SELECT title, is_completed FROM subtasks WHERE task_id = ? ORDER BY position ASC, id ASC",
        )
        .bind(task_id)
        .fetch_all(pool)
        .await?;

        let mut subtasks = Vec::with_capacity(sub_rows.len());
        for s in sub_rows {
            subtasks.push(ExportSubtask {
                title: s.try_get("title")?,
                is_completed: s.try_get::<i64, _>("is_completed")? != 0,
            });
        }

        tasks.push(ExportTask {
            id: task_id,
            project_id: row.try_get("project_id")?,
            title: row.try_get("title")?,
            description_md: row.try_get("description_md")?,
            priority: row.try_get("priority")?,
            due_date: row.try_get("due_date")?,
            due_time: row.try_get("due_time")?,
            is_completed: row.try_get::<i64, _>("is_completed")? != 0,
            completed_at: row.try_get("completed_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            tags,
            subtasks,
        });
    }

    let note_rows = sqlx::query(
        "SELECT id, project_id, title, content_md, is_pinned, is_archived, created_at, updated_at
         FROM notes WHERE user_id = ? ORDER BY id ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut notes = Vec::with_capacity(note_rows.len());
    for row in note_rows {
        let note_id: i64 = row.try_get("id")?;
        let tags = get_tags_for_note(pool, note_id).await?;
        notes.push(ExportNote {
            id: note_id,
            project_id: row.try_get("project_id")?,
            title: row.try_get("title")?,
            content_md: row.try_get("content_md")?,
            is_pinned: row.try_get::<i64, _>("is_pinned")? != 0,
            is_archived: row.try_get::<i64, _>("is_archived")? != 0,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            tags,
        });
    }

    let link_rows = sqlx::query(
        "SELECT tn.task_id, tn.note_id
         FROM task_notes tn
         INNER JOIN tasks t ON t.id = tn.task_id
         WHERE t.user_id = ?",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut task_note_links = Vec::with_capacity(link_rows.len());
    for row in link_rows {
        task_note_links.push((row.try_get("task_id")?, row.try_get("note_id")?));
    }

    Ok(WorkspaceExport {
        version: 1,
        exported_at: Utc::now().to_rfc3339(),
        projects,
        tasks,
        notes,
        task_note_links,
    })
}

pub async fn export_tasks_csv(pool: &SqlitePool, user_id: i64) -> Result<String, AppError> {
    let ws = export_workspace(pool, user_id).await?;
    let proj_map: HashMap<i64, &str> = ws
        .projects
        .iter()
        .map(|p| (p.id, p.name.as_str()))
        .collect();

    let mut out = String::from(
        "id,title,project,priority,due_date,due_time,completed,completed_at,tags,created_at\n",
    );

    for t in &ws.tasks {
        let proj = t
            .project_id
            .and_then(|pid| proj_map.get(&pid).copied())
            .unwrap_or("Inbox");
        let row = [
            t.id.to_string(),
            csv_escape(&t.title),
            csv_escape(proj),
            t.priority.to_string(),
            csv_escape(t.due_date.as_deref().unwrap_or("")),
            csv_escape(t.due_time.as_deref().unwrap_or("")),
            if t.is_completed { "true" } else { "false" }.to_string(),
            csv_escape(t.completed_at.as_deref().unwrap_or("")),
            csv_escape(&t.tags.join(";")),
            csv_escape(&t.created_at),
        ]
        .join(",");
        out.push_str(&row);
        out.push('\n');
    }

    Ok(out)
}

pub async fn export_all_notes_markdown(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<String, AppError> {
    let ws = export_workspace(pool, user_id).await?;
    let mut out = String::new();
    for (idx, note) in ws.notes.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n---\n\n");
        }
        out.push_str(&format!("# {}\n\n", note.title));
        if !note.tags.is_empty() {
            out.push_str(&format!("_Tags: {}_\n\n", note.tags.join(", ")));
        }
        out.push_str(&note.content_md);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

pub async fn import_workspace_json(
    pool: &SqlitePool,
    user_id: i64,
    json_str: &str,
) -> Result<ImportSummary, AppError> {
    let export: WorkspaceExport = serde_json::from_str(json_str)
        .map_err(|e| AppError::BadRequest(format!("Invalid workspace JSON: {e}")))?;

    if export.version != 1 {
        return Err(AppError::BadRequest(format!(
            "Unsupported workspace export version: {}",
            export.version
        )));
    }

    let now = Utc::now().to_rfc3339();
    let mut project_id_map: HashMap<i64, i64> = HashMap::new();
    let mut task_id_map: HashMap<i64, i64> = HashMap::new();
    let mut note_id_map: HashMap<i64, i64> = HashMap::new();

    for p in &export.projects {
        let res = sqlx::query(
            "INSERT INTO projects (user_id, name, description, color, icon, is_archived, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(&p.name)
        .bind(&p.description)
        .bind(&p.color)
        .bind(&p.icon)
        .bind(if p.is_archived { 1 } else { 0 })
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await?;
        project_id_map.insert(p.id, res.last_insert_rowid());
    }

    for t in &export.tasks {
        let mapped_project = t
            .project_id
            .and_then(|old| project_id_map.get(&old).copied());
        let res = sqlx::query(
            "INSERT INTO tasks (user_id, project_id, title, description_md, priority, due_date, due_time, is_completed, completed_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(mapped_project)
        .bind(&t.title)
        .bind(&t.description_md)
        .bind(t.priority.clamp(0, 3))
        .bind(&t.due_date)
        .bind(&t.due_time)
        .bind(if t.is_completed { 1 } else { 0 })
        .bind(&t.completed_at)
        .bind(&t.created_at)
        .bind(&t.updated_at)
        .execute(pool)
        .await?;

        let new_task_id = res.last_insert_rowid();
        task_id_map.insert(t.id, new_task_id);

        if !t.tags.is_empty() {
            sync_task_tags(pool, user_id, new_task_id, &t.tags).await?;
        }

        for (pos, sub) in t.subtasks.iter().enumerate() {
            sqlx::query(
                "INSERT INTO subtasks (task_id, title, is_completed, position, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(new_task_id)
            .bind(&sub.title)
            .bind(if sub.is_completed { 1 } else { 0 })
            .bind(pos as i64)
            .bind(&now)
            .bind(&now)
            .execute(pool)
            .await?;
        }
    }

    for n in &export.notes {
        let mapped_project = n
            .project_id
            .and_then(|old| project_id_map.get(&old).copied());
        let res = sqlx::query(
            "INSERT INTO notes (user_id, project_id, title, content_md, is_pinned, is_archived, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(mapped_project)
        .bind(&n.title)
        .bind(&n.content_md)
        .bind(if n.is_pinned { 1 } else { 0 })
        .bind(if n.is_archived { 1 } else { 0 })
        .bind(&n.created_at)
        .bind(&n.updated_at)
        .execute(pool)
        .await?;

        let new_note_id = res.last_insert_rowid();
        note_id_map.insert(n.id, new_note_id);

        if !n.tags.is_empty() {
            sync_note_tags(pool, user_id, new_note_id, &n.tags).await?;
        }
    }

    for (old_task_id, old_note_id) in &export.task_note_links {
        if let (Some(&new_tid), Some(&new_nid)) =
            (task_id_map.get(old_task_id), note_id_map.get(old_note_id))
        {
            sqlx::query("INSERT OR IGNORE INTO task_notes (task_id, note_id) VALUES (?, ?)")
                .bind(new_tid)
                .bind(new_nid)
                .execute(pool)
                .await?;
        }
    }

    Ok(ImportSummary {
        projects: export.projects.len(),
        tasks: export.tasks.len(),
        notes: export.notes.len(),
    })
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}
