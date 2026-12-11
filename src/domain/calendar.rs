use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Utc};
use sqlx::{Row, SqlitePool};

use crate::domain::time::{normalize_due_date, normalize_due_time};
use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct CalendarItem {
    pub kind: &'static str, // "event" | "task" | "timeline"
    pub id: i64,
    pub title: String,
    pub time_label: String,
    pub color: String,
    pub source: String,
    pub href: String,
}

#[derive(Debug, Clone)]
pub struct CalendarCell {
    pub date_str: String,
    pub day_num: u32,
    pub in_month: bool,
    pub is_today: bool,
    pub items: Vec<CalendarItem>,
}

#[derive(Debug)]
pub struct MonthCalendar {
    pub year: i32,
    pub month: u32,
    pub month_label: String,
    pub prev_month_param: String,
    pub next_month_param: String,
    pub cells: Vec<CalendarCell>,
}

#[derive(Debug, Clone)]
pub struct CalendarConnection {
    pub id: i64,
    pub provider: String,
    pub label: String,
    pub calendar_id: String,
    pub ics_url: Option<String>,
    pub last_synced_at: Option<String>,
}

pub async fn build_month_calendar(
    pool: &SqlitePool,
    user_id: i64,
    year: i32,
    month: u32,
    today: NaiveDate,
) -> Result<MonthCalendar, AppError> {
    let first_of_month = NaiveDate::from_ymd_opt(year, month, 1)
        .ok_or_else(|| AppError::BadRequest("Invalid month.".to_string()))?;

    let prev_month = if month == 1 {
        format!("{}-12", year - 1)
    } else {
        format!("{}-{:02}", year, month - 1)
    };
    let next_month = if month == 12 {
        format!("{}-01", year + 1)
    } else {
        format!("{}-{:02}", year, month + 1)
    };

    // Grid starts on Monday of the week containing day 1 and covers 6 weeks (42 cells) or 5 weeks (35 cells).
    let start_offset = i64::from(first_of_month.weekday().num_days_from_monday());
    let grid_start = first_of_month - Duration::days(start_offset);
    let total_cells = 42;
    let grid_end = grid_start + Duration::days(total_cells - 1);

    let start_str = grid_start.format("%Y-%m-%d").to_string();
    let end_str = grid_end.format("%Y-%m-%d").to_string();

    let mut by_date: HashMap<String, Vec<CalendarItem>> = HashMap::new();

    // 1. Calendar events (local + Google OAuth2 + ICS).
    let event_rows = sqlx::query(
        "SELECT id, title, event_date, start_time, end_time, source
         FROM calendar_events
         WHERE user_id = ? AND event_date >= ? AND event_date <= ?
         ORDER BY event_date ASC, CASE WHEN start_time IS NULL THEN 1 ELSE 0 END, start_time ASC",
    )
    .bind(user_id)
    .bind(&start_str)
    .bind(&end_str)
    .fetch_all(pool)
    .await?;

    for row in event_rows {
        let date: String = row.try_get("event_date")?;
        let start: Option<String> = row.try_get("start_time")?;
        let end: Option<String> = row.try_get("end_time")?;
        let source: String = row.try_get("source")?;
        let color = match source.as_str() {
            "google" => "#0f766e".to_string(),
            "ics" => "#7c3aed".to_string(),
            _ => "#2563eb".to_string(),
        };
        by_date.entry(date).or_default().push(CalendarItem {
            kind: "event",
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            time_label: format_time_range(start.as_deref(), end.as_deref()),
            color,
            source,
            href: "/calendar".to_string(),
        });
    }

    // 2. Project timeline blocks.
    let block_rows = sqlx::query(
        "SELECT b.id, b.project_id, p.name AS project_name, p.color AS project_color,
                b.block_date, b.start_time, b.end_time, b.title
         FROM timeline_blocks b
         INNER JOIN projects p ON p.id = b.project_id
         WHERE b.user_id = ? AND b.block_date >= ? AND b.block_date <= ?
         ORDER BY b.block_date ASC, CASE WHEN b.start_time IS NULL THEN 1 ELSE 0 END, b.start_time ASC",
    )
    .bind(user_id)
    .bind(&start_str)
    .bind(&end_str)
    .fetch_all(pool)
    .await?;

    for row in block_rows {
        let date: String = row.try_get("block_date")?;
        let pid: i64 = row.try_get("project_id")?;
        let pname: String = row.try_get("project_name")?;
        let focus: String = row.try_get("title")?;
        let title = if focus.is_empty() {
            pname
        } else {
            format!("{pname}: {focus}")
        };
        let start: Option<String> = row.try_get("start_time")?;
        let end: Option<String> = row.try_get("end_time")?;
        by_date.entry(date.clone()).or_default().push(CalendarItem {
            kind: "timeline",
            id: row.try_get("id")?,
            title,
            time_label: format_time_range(start.as_deref(), end.as_deref()),
            color: row.try_get("project_color")?,
            source: "timeline".to_string(),
            href: format!("/timeline?week={date}#project-{pid}"),
        });
    }

    // 3. Open tasks with due dates.
    let task_rows = sqlx::query(
        "SELECT t.id, t.title, t.due_date, t.due_time, p.color AS project_color
         FROM tasks t
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.user_id = ? AND t.is_completed = 0 AND t.due_date >= ? AND t.due_date <= ?
         ORDER BY t.due_date ASC, CASE WHEN t.due_time IS NULL THEN 1 ELSE 0 END, t.due_time ASC",
    )
    .bind(user_id)
    .bind(&start_str)
    .bind(&end_str)
    .fetch_all(pool)
    .await?;

    for row in task_rows {
        let Some(date) = row.try_get::<Option<String>, _>("due_date")? else {
            continue;
        };
        let due_time: Option<String> = row.try_get("due_time")?;
        let color: String = row
            .try_get::<Option<String>, _>("project_color")?
            .unwrap_or_else(|| "#64748b".to_string());
        by_date.entry(date).or_default().push(CalendarItem {
            kind: "task",
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            time_label: due_time.unwrap_or_default(),
            color,
            source: "task".to_string(),
            href: "/tasks".to_string(),
        });
    }

    let mut cells = Vec::with_capacity(total_cells as usize);
    for i in 0..total_cells {
        let d = grid_start + Duration::days(i);
        let date_str = d.format("%Y-%m-%d").to_string();
        cells.push(CalendarCell {
            day_num: d.day(),
            in_month: d.month() == month && d.year() == year,
            is_today: d == today,
            items: by_date.remove(&date_str).unwrap_or_default(),
            date_str,
        });
    }

    Ok(MonthCalendar {
        year,
        month,
        month_label: first_of_month.format("%B %Y").to_string(),
        prev_month_param: prev_month,
        next_month_param: next_month,
        cells,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn create_calendar_event(
    pool: &SqlitePool,
    user_id: i64,
    title: &str,
    description: &str,
    event_date: &str,
    start_time: Option<&str>,
    end_time: Option<&str>,
    source: &str,
    connection_id: Option<i64>,
    external_id: Option<&str>,
) -> Result<i64, AppError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "Event title must be between 1 and 200 characters.".to_string(),
        ));
    }

    let date = normalize_due_date(Some(event_date))
        .map_err(AppError::BadRequest)?
        .ok_or_else(|| AppError::BadRequest("Event date is required.".to_string()))?;
    let start = normalize_due_time(start_time).map_err(AppError::BadRequest)?;
    let end = normalize_due_time(end_time).map_err(AppError::BadRequest)?;
    let is_all_day = if start.is_none() { 1 } else { 0 };
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "INSERT INTO calendar_events
            (user_id, connection_id, external_id, title, description, event_date, start_time, end_time, is_all_day, source, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(connection_id)
    .bind(external_id)
    .bind(title)
    .bind(description.trim())
    .bind(&date)
    .bind(start)
    .bind(end)
    .bind(is_all_day)
    .bind(source)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub struct UpdateCalendarEventInput {
    pub title: Option<String>,
    pub description: Option<String>,
    pub event_date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub clear_times: bool,
}

pub async fn update_calendar_event(
    pool: &SqlitePool,
    user_id: i64,
    event_id: i64,
    input: UpdateCalendarEventInput,
) -> Result<(), AppError> {
    let row = sqlx::query(
        "SELECT title, description, event_date, start_time, end_time
         FROM calendar_events
         WHERE id = ? AND user_id = ?",
    )
    .bind(event_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };

    let current_title: String = row.try_get("title")?;
    let current_desc: String = row.try_get("description")?;
    let current_date: String = row.try_get("event_date")?;
    let current_start: Option<String> = row.try_get("start_time")?;
    let current_end: Option<String> = row.try_get("end_time")?;

    let title = match input.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err(AppError::BadRequest(
                    "Event title must be between 1 and 200 characters.".to_string(),
                ));
            }
            trimmed
        }
        None => current_title,
    };

    let description = match input.description {
        Some(d) => d.trim().to_string(),
        None => current_desc,
    };

    let date = match input.event_date {
        Some(ref d) => normalize_due_date(Some(d))
            .map_err(AppError::BadRequest)?
            .ok_or_else(|| AppError::BadRequest("Event date is required.".to_string()))?,
        None => current_date,
    };

    let (start, end) = if input.clear_times {
        (None, None)
    } else {
        let s = match input.start_time {
            Some(ref st) => normalize_due_time(Some(st)).map_err(AppError::BadRequest)?,
            None => current_start,
        };
        let e = match input.end_time {
            Some(ref et) => normalize_due_time(Some(et)).map_err(AppError::BadRequest)?,
            None => current_end,
        };
        (s, e)
    };
    let is_all_day = if start.is_none() { 1 } else { 0 };
    let now = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE calendar_events
         SET title = ?, description = ?, event_date = ?, start_time = ?, end_time = ?, is_all_day = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&title)
    .bind(&description)
    .bind(&date)
    .bind(&start)
    .bind(&end)
    .bind(is_all_day)
    .bind(&now)
    .bind(event_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn delete_calendar_event(
    pool: &SqlitePool,
    user_id: i64,
    event_id: i64,
) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM calendar_events WHERE id = ? AND user_id = ?")
        .bind(event_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn list_connections(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<CalendarConnection>, AppError> {
    let rows = sqlx::query(
        "SELECT id, provider, label, calendar_id, ics_url, last_synced_at
         FROM calendar_connections
         WHERE user_id = ?
         ORDER BY id ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(CalendarConnection {
            id: row.try_get("id")?,
            provider: row.try_get("provider")?,
            label: row.try_get("label")?,
            calendar_id: row.try_get("calendar_id")?,
            ics_url: row.try_get("ics_url")?,
            last_synced_at: row.try_get("last_synced_at")?,
        });
    }
    Ok(out)
}

pub async fn add_ics_connection(
    pool: &SqlitePool,
    user_id: i64,
    label: &str,
    ics_url: &str,
) -> Result<i64, AppError> {
    let url = ics_url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::BadRequest(
            "ICS feed URL must start with https:// or http://.".to_string(),
        ));
    }
    let clean_label = {
        let l = label.trim();
        if l.is_empty() {
            "Google ICS Feed"
        } else {
            l
        }
    };
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO calendar_connections (user_id, provider, label, ics_url, created_at, updated_at)
         VALUES (?, 'ics', ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(clean_label)
    .bind(url)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(res.last_insert_rowid())
}

pub async fn delete_connection(
    pool: &SqlitePool,
    user_id: i64,
    conn_id: i64,
) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM calendar_connections WHERE id = ? AND user_id = ?")
        .bind(conn_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

fn format_time_range(start: Option<&str>, end: Option<&str>) -> String {
    match (start, end) {
        (Some(s), Some(e)) => format!("{s}-{e}"),
        (Some(s), None) => s.to_string(),
        _ => String::new(),
    }
}
