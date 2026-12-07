use chrono::{NaiveDate, Utc};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};

use crate::domain::markdown::render_safe_markdown;
use crate::domain::note::{list_linked_notes_for_task, LinkedNoteRef};
use crate::domain::recurrence::{
    create_recurrence_rule, get_recurrence_rule, next_due_date, RecurrenceInput,
};
use crate::domain::tag::{get_tags_for_task, parse_tag_csv, sync_task_tags};
use crate::domain::time::{normalize_due_date, normalize_due_time, today_in_tz};
use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskView {
    Inbox,
    Today,
    Upcoming,
    Overdue,
    All,
    Completed,
    Project(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskSort {
    DueDate,
    Priority,
    Created,
}

impl TaskSort {
    pub fn from_param(s: Option<&str>) -> Self {
        match s {
            Some("priority") => Self::Priority,
            Some("created") => Self::Created,
            _ => Self::DueDate,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DueDate => "due",
            Self::Priority => "priority",
            Self::Created => "created",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskListItem {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub project_color: Option<String>,
    pub title: String,
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub is_completed: bool,
    pub completed_at: Option<String>,
    pub subtask_total: i64,
    pub subtask_done: i64,
    pub is_overdue: bool,
    pub is_recurring: bool,
}

#[derive(Debug, Clone)]
pub struct TaskDetail {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub description_md: String,
    pub description_html: String,
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub is_completed: bool,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub tags_csv: String,
    pub linked_notes: Vec<LinkedNoteRef>,
    pub subtasks: Vec<Subtask>,
    pub recurrence_frequency: String,
    pub recurrence_interval: i64,
    pub recurrence_weekdays: String,
    pub recurrence_end_date: String,
}

#[derive(Debug, Clone)]
pub struct Subtask {
    pub id: i64,
    pub task_id: i64,
    pub title: String,
    pub is_completed: bool,
}

#[derive(Debug)]
pub struct CreateTaskInput {
    pub title: String,
    pub description_md: String,
    pub project_id: Option<i64>,
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
}

#[derive(Debug)]
pub struct UpdateTaskInput {
    pub title: String,
    pub description_md: String,
    pub project_id: Option<i64>,
    pub priority: i64,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub tags_csv: Option<String>,
    pub recurrence: Option<RecurrenceInput>,
}

#[derive(Debug, Default)]
pub struct TaskFilter {
    pub priority: Option<i64>,
    pub query: Option<String>,
}

pub async fn list_tasks(
    pool: &SqlitePool,
    user_id: i64,
    view: TaskView,
    today: &str,
    sort: TaskSort,
    filter: &TaskFilter,
) -> Result<Vec<TaskListItem>, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT t.id, t.project_id, p.name AS project_name, p.color AS project_color,
                t.title, t.priority, t.due_date, t.due_time, t.is_completed, t.completed_at,
                t.recurrence_rule_id,
                (SELECT COUNT(*) FROM subtasks s WHERE s.task_id = t.id) AS subtask_total,
                (SELECT COUNT(*) FROM subtasks s WHERE s.task_id = t.id AND s.is_completed = 1) AS subtask_done
         FROM tasks t
         LEFT JOIN projects p ON p.id = t.project_id AND p.user_id = t.user_id
         WHERE t.user_id = ",
    );
    qb.push_bind(user_id);

    match view {
        TaskView::Inbox => {
            qb.push(" AND t.is_completed = 0 AND t.project_id IS NULL");
        }
        TaskView::Today => {
            qb.push(" AND t.is_completed = 0 AND t.due_date IS NOT NULL AND t.due_date <= ");
            qb.push_bind(today);
        }
        TaskView::Upcoming => {
            qb.push(" AND t.is_completed = 0 AND t.due_date IS NOT NULL AND t.due_date > ");
            qb.push_bind(today);
        }
        TaskView::Overdue => {
            qb.push(" AND t.is_completed = 0 AND t.due_date IS NOT NULL AND t.due_date < ");
            qb.push_bind(today);
        }
        TaskView::All => {
            qb.push(" AND t.is_completed = 0");
        }
        TaskView::Completed => {
            qb.push(" AND t.is_completed = 1");
        }
        TaskView::Project(project_id) => {
            qb.push(" AND t.is_completed = 0 AND t.project_id = ");
            qb.push_bind(project_id);
        }
    }

    if let Some(priority) = filter.priority {
        if (0..=3).contains(&priority) {
            qb.push(" AND t.priority = ");
            qb.push_bind(priority);
        }
    }

    if let Some(q) = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pattern = format!("%{q}%");
        qb.push(" AND (t.title LIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" OR t.description_md LIKE ");
        qb.push_bind(pattern);
        qb.push(")");
    }

    match (view, sort) {
        (TaskView::Completed, _) => {
            qb.push(" ORDER BY t.completed_at DESC, t.id DESC");
        }
        (_, TaskSort::Priority) => {
            qb.push(" ORDER BY t.priority DESC, CASE WHEN t.due_date IS NULL THEN 1 ELSE 0 END, t.due_date ASC, t.due_time ASC, t.id DESC");
        }
        (_, TaskSort::Created) => {
            qb.push(" ORDER BY t.created_at DESC, t.id DESC");
        }
        (_, TaskSort::DueDate) => {
            qb.push(" ORDER BY CASE WHEN t.due_date IS NULL THEN 1 ELSE 0 END, t.due_date ASC, CASE WHEN t.due_time IS NULL THEN 1 ELSE 0 END, t.due_time ASC, t.priority DESC, t.id DESC");
        }
    }

    qb.push(" LIMIT 200");

    let rows = qb.build().fetch_all(pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let due_date: Option<String> = row.try_get("due_date")?;
        let is_completed = row.try_get::<i64, _>("is_completed")? != 0;
        let is_overdue = !is_completed && due_date.as_deref().map(|d| d < today).unwrap_or(false);

        let recurrence_rule_id: Option<i64> = row.try_get("recurrence_rule_id")?;

        items.push(TaskListItem {
            id: row.try_get("id")?,
            project_id: row.try_get("project_id")?,
            project_name: row.try_get("project_name")?,
            project_color: row.try_get("project_color")?,
            title: row.try_get("title")?,
            priority: row.try_get("priority")?,
            due_date,
            due_time: row.try_get("due_time")?,
            is_completed,
            completed_at: row.try_get("completed_at")?,
            subtask_total: row.try_get("subtask_total")?,
            subtask_done: row.try_get("subtask_done")?,
            is_overdue,
            is_recurring: recurrence_rule_id.is_some(),
        });
    }

    Ok(items)
}

pub async fn get_task_item(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    today: &str,
) -> Result<Option<TaskListItem>, AppError> {
    let row = sqlx::query(
        "SELECT t.id, t.project_id, p.name AS project_name, p.color AS project_color,
                t.title, t.priority, t.due_date, t.due_time, t.is_completed, t.completed_at,
                t.recurrence_rule_id,
                (SELECT COUNT(*) FROM subtasks s WHERE s.task_id = t.id) AS subtask_total,
                (SELECT COUNT(*) FROM subtasks s WHERE s.task_id = t.id AND s.is_completed = 1) AS subtask_done
         FROM tasks t
         LEFT JOIN projects p ON p.id = t.project_id AND p.user_id = t.user_id
         WHERE t.id = ? AND t.user_id = ?",
    )
    .bind(task_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let due_date: Option<String> = row.try_get("due_date")?;
    let is_completed = row.try_get::<i64, _>("is_completed")? != 0;
    let is_overdue = !is_completed && due_date.as_deref().map(|d| d < today).unwrap_or(false);

    let recurrence_rule_id: Option<i64> = row.try_get("recurrence_rule_id")?;

    Ok(Some(TaskListItem {
        id: row.try_get("id")?,
        project_id: row.try_get("project_id")?,
        project_name: row.try_get("project_name")?,
        project_color: row.try_get("project_color")?,
        title: row.try_get("title")?,
        priority: row.try_get("priority")?,
        due_date,
        due_time: row.try_get("due_time")?,
        is_completed,
        completed_at: row.try_get("completed_at")?,
        subtask_total: row.try_get("subtask_total")?,
        subtask_done: row.try_get("subtask_done")?,
        is_overdue,
        is_recurring: recurrence_rule_id.is_some(),
    }))
}

pub async fn get_task_detail(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
) -> Result<Option<TaskDetail>, AppError> {
    let row = sqlx::query(
        "SELECT id, project_id, recurrence_rule_id, title, description_md, priority, due_date, due_time,
                is_completed, completed_at, created_at, updated_at
         FROM tasks
         WHERE id = ? AND user_id = ?",
    )
    .bind(task_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let subtask_rows = sqlx::query(
        "SELECT id, task_id, title, is_completed
         FROM subtasks
         WHERE task_id = ?
         ORDER BY position ASC, id ASC",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?;

    let mut subtasks = Vec::with_capacity(subtask_rows.len());
    for s in subtask_rows {
        subtasks.push(Subtask {
            id: s.try_get("id")?,
            task_id: s.try_get("task_id")?,
            title: s.try_get("title")?,
            is_completed: s.try_get::<i64, _>("is_completed")? != 0,
        });
    }

    let description_md: String = row.try_get("description_md")?;
    let description_html = render_safe_markdown(&description_md);
    let tags_csv = get_tags_for_task(pool, task_id).await?.join(", ");
    let linked_notes = list_linked_notes_for_task(pool, user_id, task_id).await?;
    let recurrence_rule_id: Option<i64> = row.try_get("recurrence_rule_id")?;
    let rule = match recurrence_rule_id {
        Some(rid) => get_recurrence_rule(pool, user_id, rid).await?,
        None => None,
    };

    let (recurrence_frequency, recurrence_interval, recurrence_weekdays, recurrence_end_date) =
        match rule {
            Some(r) => (
                r.frequency,
                r.interval_value,
                r.weekdays.unwrap_or_default(),
                r.end_date.unwrap_or_default(),
            ),
            None => ("none".to_string(), 1, String::new(), String::new()),
        };

    Ok(Some(TaskDetail {
        id: row.try_get("id")?,
        project_id: row.try_get("project_id")?,
        title: row.try_get("title")?,
        description_md,
        description_html,
        priority: row.try_get("priority")?,
        due_date: row.try_get("due_date")?,
        due_time: row.try_get("due_time")?,
        is_completed: row.try_get::<i64, _>("is_completed")? != 0,
        completed_at: row.try_get("completed_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        tags_csv,
        linked_notes,
        subtasks,
        recurrence_frequency,
        recurrence_interval,
        recurrence_weekdays,
        recurrence_end_date,
    }))
}

pub async fn create_task(
    pool: &SqlitePool,
    user_id: i64,
    input: CreateTaskInput,
) -> Result<i64, AppError> {
    let title = input.title.trim();
    if title.is_empty() || title.len() > 240 {
        return Err(AppError::BadRequest(
            "Task title must be between 1 and 240 characters.".to_string(),
        ));
    }

    let priority = input.priority.clamp(0, 3);
    let due_date = normalize_due_date(input.due_date.as_deref()).map_err(AppError::BadRequest)?;
    let due_time = if due_date.is_some() {
        normalize_due_time(input.due_time.as_deref()).map_err(AppError::BadRequest)?
    } else {
        None
    };

    let project_id = verify_project_ownership(pool, user_id, input.project_id).await?;
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "INSERT INTO tasks (user_id, project_id, title, description_md, priority, due_date, due_time, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(project_id)
    .bind(title)
    .bind(input.description_md.trim())
    .bind(priority)
    .bind(due_date)
    .bind(due_time)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub async fn update_task(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    input: UpdateTaskInput,
) -> Result<(), AppError> {
    let title = input.title.trim();
    if title.is_empty() || title.len() > 240 {
        return Err(AppError::BadRequest(
            "Task title must be between 1 and 240 characters.".to_string(),
        ));
    }

    let priority = input.priority.clamp(0, 3);
    let due_date = normalize_due_date(input.due_date.as_deref()).map_err(AppError::BadRequest)?;
    let due_time = if due_date.is_some() {
        normalize_due_time(input.due_time.as_deref()).map_err(AppError::BadRequest)?
    } else {
        None
    };
    let project_id = verify_project_ownership(pool, user_id, input.project_id).await?;
    let now = Utc::now().to_rfc3339();

    let recurrence_rule_id = match input.recurrence.as_ref() {
        Some(rec) => create_recurrence_rule(pool, user_id, rec, due_date.as_deref()).await?,
        None => sqlx::query_scalar::<_, Option<i64>>(
            "SELECT recurrence_rule_id FROM tasks WHERE id = ? AND user_id = ?",
        )
        .bind(task_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?
        .flatten(),
    };

    let res = sqlx::query(
        "UPDATE tasks
         SET title = ?, description_md = ?, project_id = ?, recurrence_rule_id = ?, priority = ?, due_date = ?, due_time = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(title)
    .bind(input.description_md.trim())
    .bind(project_id)
    .bind(recurrence_rule_id)
    .bind(priority)
    .bind(due_date)
    .bind(due_time)
    .bind(&now)
    .bind(task_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    if let Some(tags_raw) = input.tags_csv {
        let tags = parse_tag_csv(&tags_raw);
        sync_task_tags(pool, user_id, task_id, &tags).await?;
    }

    Ok(())
}

pub async fn toggle_task_complete(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    tz_name: &str,
) -> Result<bool, AppError> {
    let row = sqlx::query(
        "SELECT project_id, recurrence_rule_id, title, description_md, priority, due_date, due_time, is_completed
         FROM tasks
         WHERE id = ? AND user_id = ?",
    )
    .bind(task_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };

    let currently_completed = row.try_get::<i64, _>("is_completed")? != 0;
    let next_completed = !currently_completed;
    let now = Utc::now().to_rfc3339();
    let completed_at = if next_completed {
        Some(now.clone())
    } else {
        None
    };

    let recurrence_rule_id: Option<i64> = row.try_get("recurrence_rule_id")?;

    sqlx::query(
        "UPDATE tasks
         SET is_completed = ?, completed_at = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(if next_completed { 1 } else { 0 })
    .bind(completed_at)
    .bind(&now)
    .bind(task_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    // Lazy recurrence spawning: when completing a recurring task, create the next open occurrence.
    if next_completed {
        if let Some(rule_id) = recurrence_rule_id {
            if let Some(rule) = get_recurrence_rule(pool, user_id, rule_id).await? {
                let due_date_str: Option<String> = row.try_get("due_date")?;
                let base_date = due_date_str
                    .as_deref()
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                    .unwrap_or_else(|| today_in_tz(tz_name));

                if let Some(next_date) = next_due_date(&rule, base_date) {
                    let next_due_str = next_date.format("%Y-%m-%d").to_string();
                    let project_id: Option<i64> = row.try_get("project_id")?;
                    let title: String = row.try_get("title")?;
                    let description_md: String = row.try_get("description_md")?;
                    let priority: i64 = row.try_get("priority")?;
                    let due_time: Option<String> = row.try_get("due_time")?;

                    let new_res = sqlx::query(
                        "INSERT INTO tasks (user_id, project_id, recurrence_rule_id, title, description_md, priority, due_date, due_time, created_at, updated_at)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(user_id)
                    .bind(project_id)
                    .bind(rule_id)
                    .bind(&title)
                    .bind(&description_md)
                    .bind(priority)
                    .bind(&next_due_str)
                    .bind(&due_time)
                    .bind(&now)
                    .bind(&now)
                    .execute(pool)
                    .await?;

                    let new_task_id = new_res.last_insert_rowid();

                    // Copy tags and reset subtasks on the new occurrence.
                    let tags = get_tags_for_task(pool, task_id).await?;
                    if !tags.is_empty() {
                        sync_task_tags(pool, user_id, new_task_id, &tags).await?;
                    }

                    let sub_rows = sqlx::query(
                        "SELECT title, position FROM subtasks WHERE task_id = ? ORDER BY position ASC, id ASC",
                    )
                    .bind(task_id)
                    .fetch_all(pool)
                    .await?;
                    for s in sub_rows {
                        let stitle: String = s.try_get("title")?;
                        let pos: i64 = s.try_get("position")?;
                        sqlx::query(
                            "INSERT INTO subtasks (task_id, title, is_completed, position, created_at, updated_at)
                             VALUES (?, ?, 0, ?, ?, ?)",
                        )
                        .bind(new_task_id)
                        .bind(&stitle)
                        .bind(pos)
                        .bind(&now)
                        .bind(&now)
                        .execute(pool)
                        .await?;
                    }
                }
            }
        }
    }

    Ok(next_completed)
}

pub async fn delete_task(pool: &SqlitePool, user_id: i64, task_id: i64) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM tasks WHERE id = ? AND user_id = ?")
        .bind(task_id)
        .bind(user_id)
        .execute(pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn bulk_complete_tasks(
    pool: &SqlitePool,
    user_id: i64,
    ids: &[i64],
    complete: bool,
) -> Result<u64, AppError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let now = Utc::now().to_rfc3339();
    let completed_at = if complete { Some(now.clone()) } else { None };

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("UPDATE tasks SET is_completed = ");
    qb.push_bind(if complete { 1 } else { 0 });
    qb.push(", completed_at = ");
    qb.push_bind(completed_at);
    qb.push(", updated_at = ");
    qb.push_bind(&now);
    qb.push(" WHERE user_id = ");
    qb.push_bind(user_id);
    qb.push(" AND id IN (");
    let mut separated = qb.separated(", ");
    for id in ids {
        separated.push_bind(id);
    }
    separated.push_unseparated(")");

    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

pub async fn bulk_move_tasks(
    pool: &SqlitePool,
    user_id: i64,
    ids: &[i64],
    project_id: Option<i64>,
) -> Result<u64, AppError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let project_id = verify_project_ownership(pool, user_id, project_id).await?;
    let now = Utc::now().to_rfc3339();

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("UPDATE tasks SET project_id = ");
    qb.push_bind(project_id);
    qb.push(", updated_at = ");
    qb.push_bind(&now);
    qb.push(" WHERE user_id = ");
    qb.push_bind(user_id);
    qb.push(" AND id IN (");
    let mut separated = qb.separated(", ");
    for id in ids {
        separated.push_bind(id);
    }
    separated.push_unseparated(")");

    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

pub async fn bulk_delete_tasks(
    pool: &SqlitePool,
    user_id: i64,
    ids: &[i64],
) -> Result<u64, AppError> {
    if ids.is_empty() {
        return Ok(0);
    }

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("DELETE FROM tasks WHERE user_id = ");
    qb.push_bind(user_id);
    qb.push(" AND id IN (");
    let mut separated = qb.separated(", ");
    for id in ids {
        separated.push_bind(id);
    }
    separated.push_unseparated(")");

    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

pub async fn add_subtask(
    pool: &SqlitePool,
    user_id: i64,
    task_id: i64,
    title: &str,
) -> Result<i64, AppError> {
    let title = title.trim();
    if title.is_empty() || title.len() > 240 {
        return Err(AppError::BadRequest(
            "Subtask title must be between 1 and 240 characters.".to_string(),
        ));
    }

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM tasks WHERE id = ? AND user_id = ?")
            .bind(task_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO subtasks (task_id, title, created_at, updated_at) VALUES (?, ?, ?, ?)",
    )
    .bind(task_id)
    .bind(title)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub async fn toggle_subtask(
    pool: &SqlitePool,
    user_id: i64,
    subtask_id: i64,
) -> Result<i64, AppError> {
    let row = sqlx::query(
        "SELECT s.task_id
         FROM subtasks s
         INNER JOIN tasks t ON t.id = s.task_id
         WHERE s.id = ? AND t.user_id = ?",
    )
    .bind(subtask_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };
    let task_id: i64 = row.try_get("task_id")?;
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE subtasks
         SET is_completed = CASE WHEN is_completed = 0 THEN 1 ELSE 0 END,
             updated_at = ?
         WHERE id = ?",
    )
    .bind(&now)
    .bind(subtask_id)
    .execute(pool)
    .await?;

    Ok(task_id)
}

pub async fn delete_subtask(
    pool: &SqlitePool,
    user_id: i64,
    subtask_id: i64,
) -> Result<i64, AppError> {
    let row = sqlx::query(
        "SELECT s.task_id
         FROM subtasks s
         INNER JOIN tasks t ON t.id = s.task_id
         WHERE s.id = ? AND t.user_id = ?",
    )
    .bind(subtask_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };
    let task_id: i64 = row.try_get("task_id")?;

    sqlx::query("DELETE FROM subtasks WHERE id = ?")
        .bind(subtask_id)
        .execute(pool)
        .await?;

    Ok(task_id)
}

async fn verify_project_ownership(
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
