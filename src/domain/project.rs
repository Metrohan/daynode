use chrono::Utc;
use sqlx::{Row, SqlitePool};

use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub color: String,
    pub icon: String,
    pub priority: i64,
    pub is_archived: bool,
    pub open_task_count: i64,
    pub note_count: i64,
}

impl Project {
    pub fn priority_label(&self) -> &'static str {
        match self.priority {
            3 => "Focus",
            2 => "High",
            1 => "Normal",
            _ => "Low",
        }
    }
}

#[derive(Debug)]
pub struct ProjectInput {
    pub name: String,
    pub description: String,
    pub color: String,
    pub icon: String,
    pub priority: i64,
}

pub fn normalize_color(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        trimmed.to_ascii_lowercase()
    } else {
        "#64748b".to_string()
    }
}

pub fn normalize_icon(input: &str) -> String {
    let trimmed = input.trim();
    if !trimmed.is_empty()
        && trimmed.len() <= 24
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        trimmed.to_string()
    } else {
        "folder".to_string()
    }
}

pub async fn list_projects(
    pool: &SqlitePool,
    user_id: i64,
    include_archived: bool,
) -> Result<Vec<Project>, AppError> {
    let sql = if include_archived {
        "SELECT p.id, p.name, p.description, p.color, p.icon, p.priority, p.is_archived,
                (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id AND t.user_id = p.user_id AND t.is_completed = 0) AS open_task_count,
                (SELECT COUNT(*) FROM notes n WHERE n.project_id = p.id AND n.user_id = p.user_id AND n.is_archived = 0) AS note_count
         FROM projects p
         WHERE p.user_id = ?
         ORDER BY p.is_archived ASC, p.priority DESC, p.position ASC, p.name COLLATE NOCASE ASC"
    } else {
        "SELECT p.id, p.name, p.description, p.color, p.icon, p.priority, p.is_archived,
                (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id AND t.user_id = p.user_id AND t.is_completed = 0) AS open_task_count,
                (SELECT COUNT(*) FROM notes n WHERE n.project_id = p.id AND n.user_id = p.user_id AND n.is_archived = 0) AS note_count
         FROM projects p
         WHERE p.user_id = ? AND p.is_archived = 0
         ORDER BY p.priority DESC, p.position ASC, p.name COLLATE NOCASE ASC"
    };

    let rows = sqlx::query(sql).bind(user_id).fetch_all(pool).await?;
    let mut projects = Vec::with_capacity(rows.len());
    for row in rows {
        projects.push(Project {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            color: row.try_get("color")?,
            icon: row.try_get("icon")?,
            priority: row.try_get("priority")?,
            is_archived: row.try_get::<i64, _>("is_archived")? != 0,
            open_task_count: row.try_get("open_task_count")?,
            note_count: row.try_get("note_count")?,
        });
    }
    Ok(projects)
}

pub async fn get_project(
    pool: &SqlitePool,
    user_id: i64,
    project_id: i64,
) -> Result<Option<Project>, AppError> {
    let row = sqlx::query(
        "SELECT p.id, p.name, p.description, p.color, p.icon, p.priority, p.is_archived,
                (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id AND t.user_id = p.user_id AND t.is_completed = 0) AS open_task_count,
                (SELECT COUNT(*) FROM notes n WHERE n.project_id = p.id AND n.user_id = p.user_id AND n.is_archived = 0) AS note_count
         FROM projects p
         WHERE p.id = ? AND p.user_id = ?",
    )
    .bind(project_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(Project {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        color: row.try_get("color")?,
        icon: row.try_get("icon")?,
        priority: row.try_get("priority")?,
        is_archived: row.try_get::<i64, _>("is_archived")? != 0,
        open_task_count: row.try_get("open_task_count")?,
        note_count: row.try_get("note_count")?,
    }))
}

pub async fn create_project(
    pool: &SqlitePool,
    user_id: i64,
    input: ProjectInput,
) -> Result<i64, AppError> {
    let name = input.name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err(AppError::BadRequest(
            "Project name must be between 1 and 80 characters.".to_string(),
        ));
    }

    let description = input.description.trim();
    let color = normalize_color(&input.color);
    let icon = normalize_icon(&input.icon);
    let priority = input.priority.clamp(0, 3);
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "INSERT INTO projects (user_id, name, description, color, icon, priority, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(name)
    .bind(description)
    .bind(&color)
    .bind(&icon)
    .bind(priority)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub async fn update_project(
    pool: &SqlitePool,
    user_id: i64,
    project_id: i64,
    input: ProjectInput,
) -> Result<(), AppError> {
    let name = input.name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err(AppError::BadRequest(
            "Project name must be between 1 and 80 characters.".to_string(),
        ));
    }

    let description = input.description.trim();
    let color = normalize_color(&input.color);
    let icon = normalize_icon(&input.icon);
    let priority = input.priority.clamp(0, 3);
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "UPDATE projects
         SET name = ?, description = ?, color = ?, icon = ?, priority = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(name)
    .bind(description)
    .bind(&color)
    .bind(&icon)
    .bind(priority)
    .bind(&now)
    .bind(project_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn set_project_priority(
    pool: &SqlitePool,
    user_id: i64,
    project_id: i64,
    priority: i64,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE projects
         SET priority = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(priority.clamp(0, 3))
    .bind(&now)
    .bind(project_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn toggle_archive_project(
    pool: &SqlitePool,
    user_id: i64,
    project_id: i64,
) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE projects
         SET is_archived = CASE WHEN is_archived = 0 THEN 1 ELSE 0 END,
             updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&now)
    .bind(project_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn delete_project(
    pool: &SqlitePool,
    user_id: i64,
    project_id: i64,
) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM projects WHERE id = ? AND user_id = ?")
        .bind(project_id)
        .bind(user_id)
        .execute(pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}
