use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Utc};
use sqlx::{Row, SqlitePool};

use crate::domain::time::{normalize_due_date, normalize_due_time};
use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct TimelineBlock {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub project_color: String,
    pub block_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct WeekDayColumn {
    pub date_str: String,
    pub day_name: String,
    pub short_date: String,
    pub is_today: bool,
    pub blocks: Vec<TimelineBlock>,
}

#[derive(Debug, Clone)]
pub struct ProjectWeekSummary {
    pub project_id: i64,
    pub project_name: String,
    pub project_color: String,
    pub block_count: usize,
    pub planned_minutes: i64,
}

impl ProjectWeekSummary {
    pub fn hours_label(&self) -> String {
        if self.planned_minutes <= 0 {
            format!("{} blocks", self.block_count)
        } else {
            let hours = self.planned_minutes / 60;
            let mins = self.planned_minutes % 60;
            if mins == 0 {
                format!("{} blocks · {}h", self.block_count, hours)
            } else {
                format!("{} blocks · {}h {}m", self.block_count, hours, mins)
            }
        }
    }
}

#[derive(Debug)]
pub struct WeekTimeline {
    pub monday_str: String,
    pub sunday_str: String,
    pub prev_week_str: String,
    pub next_week_str: String,
    pub days: Vec<WeekDayColumn>,
    pub summaries: Vec<ProjectWeekSummary>,
}

#[derive(Debug)]
pub struct CreateTimelineBlockInput {
    pub project_id: i64,
    pub block_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub title: String,
}

/// Return the Monday of the ISO week containing `anchor`.
pub fn week_monday(anchor: NaiveDate) -> NaiveDate {
    let offset = i64::from(anchor.weekday().num_days_from_monday());
    anchor - Duration::days(offset)
}

pub async fn get_week_timeline(
    pool: &SqlitePool,
    user_id: i64,
    anchor: NaiveDate,
    today: NaiveDate,
) -> Result<WeekTimeline, AppError> {
    let monday = week_monday(anchor);
    let sunday = monday + Duration::days(6);
    let monday_str = monday.format("%Y-%m-%d").to_string();
    let sunday_str = sunday.format("%Y-%m-%d").to_string();
    let prev_week_str = (monday - Duration::days(7)).format("%Y-%m-%d").to_string();
    let next_week_str = (monday + Duration::days(7)).format("%Y-%m-%d").to_string();

    let rows = sqlx::query(
        "SELECT b.id, b.project_id, p.name AS project_name, p.color AS project_color,
                b.block_date, b.start_time, b.end_time, b.title
         FROM timeline_blocks b
         INNER JOIN projects p ON p.id = b.project_id
         WHERE b.user_id = ? AND b.block_date >= ? AND b.block_date <= ?
         ORDER BY b.block_date ASC,
                  CASE WHEN b.start_time IS NULL THEN 1 ELSE 0 END,
                  b.start_time ASC,
                  b.id ASC",
    )
    .bind(user_id)
    .bind(&monday_str)
    .bind(&sunday_str)
    .fetch_all(pool)
    .await?;

    let mut by_date: HashMap<String, Vec<TimelineBlock>> = HashMap::new();
    let mut summary_map: HashMap<i64, ProjectWeekSummary> = HashMap::new();

    for row in rows {
        let block = TimelineBlock {
            id: row.try_get("id")?,
            project_id: row.try_get("project_id")?,
            project_name: row.try_get("project_name")?,
            project_color: row.try_get("project_color")?,
            block_date: row.try_get("block_date")?,
            start_time: row.try_get("start_time")?,
            end_time: row.try_get("end_time")?,
            title: row.try_get("title")?,
        };

        let mins = calc_block_minutes(block.start_time.as_deref(), block.end_time.as_deref());
        let entry = summary_map
            .entry(block.project_id)
            .or_insert_with(|| ProjectWeekSummary {
                project_id: block.project_id,
                project_name: block.project_name.clone(),
                project_color: block.project_color.clone(),
                block_count: 0,
                planned_minutes: 0,
            });
        entry.block_count += 1;
        entry.planned_minutes += mins;

        by_date
            .entry(block.block_date.clone())
            .or_default()
            .push(block);
    }

    let mut days = Vec::with_capacity(7);
    for i in 0..7 {
        let d = monday + Duration::days(i);
        let date_str = d.format("%Y-%m-%d").to_string();
        days.push(WeekDayColumn {
            day_name: d.format("%a").to_string(),
            short_date: d.format("%b %d").to_string(),
            is_today: d == today,
            blocks: by_date.remove(&date_str).unwrap_or_default(),
            date_str,
        });
    }

    let mut summaries: Vec<ProjectWeekSummary> = summary_map.into_values().collect();
    summaries.sort_by(|a, b| {
        b.block_count
            .cmp(&a.block_count)
            .then_with(|| a.project_name.cmp(&b.project_name))
    });

    Ok(WeekTimeline {
        monday_str,
        sunday_str,
        prev_week_str,
        next_week_str,
        days,
        summaries,
    })
}

pub async fn list_day_blocks(
    pool: &SqlitePool,
    user_id: i64,
    date_str: &str,
) -> Result<Vec<TimelineBlock>, AppError> {
    let rows = sqlx::query(
        "SELECT b.id, b.project_id, p.name AS project_name, p.color AS project_color,
                b.block_date, b.start_time, b.end_time, b.title
         FROM timeline_blocks b
         INNER JOIN projects p ON p.id = b.project_id
         WHERE b.user_id = ? AND b.block_date = ?
         ORDER BY CASE WHEN b.start_time IS NULL THEN 1 ELSE 0 END,
                  b.start_time ASC,
                  b.id ASC",
    )
    .bind(user_id)
    .bind(date_str)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(TimelineBlock {
            id: row.try_get("id")?,
            project_id: row.try_get("project_id")?,
            project_name: row.try_get("project_name")?,
            project_color: row.try_get("project_color")?,
            block_date: row.try_get("block_date")?,
            start_time: row.try_get("start_time")?,
            end_time: row.try_get("end_time")?,
            title: row.try_get("title")?,
        });
    }
    Ok(out)
}

pub async fn create_timeline_block(
    pool: &SqlitePool,
    user_id: i64,
    input: CreateTimelineBlockInput,
) -> Result<i64, AppError> {
    let block_date = normalize_due_date(Some(&input.block_date))
        .map_err(AppError::BadRequest)?
        .ok_or_else(|| AppError::BadRequest("Block date is required.".to_string()))?;

    let start_time =
        normalize_due_time(input.start_time.as_deref()).map_err(AppError::BadRequest)?;
    let end_time = normalize_due_time(input.end_time.as_deref()).map_err(AppError::BadRequest)?;

    let project_exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM projects WHERE id = ? AND user_id = ?")
            .bind(input.project_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    if project_exists.is_none() {
        return Err(AppError::BadRequest(
            "Selected project not found.".to_string(),
        ));
    }

    let title = input.title.trim();
    if title.chars().count() > 160 {
        return Err(AppError::BadRequest(
            "Block focus note must be 160 characters or less.".to_string(),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO timeline_blocks (user_id, project_id, block_date, start_time, end_time, title, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(input.project_id)
    .bind(&block_date)
    .bind(start_time)
    .bind(end_time)
    .bind(title)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub async fn move_timeline_block(
    pool: &SqlitePool,
    user_id: i64,
    block_id: i64,
    new_date: &str,
) -> Result<(), AppError> {
    let block_date = normalize_due_date(Some(new_date))
        .map_err(AppError::BadRequest)?
        .ok_or_else(|| AppError::BadRequest("Target date is required.".to_string()))?;
    let now = Utc::now().to_rfc3339();

    let res = sqlx::query(
        "UPDATE timeline_blocks SET block_date = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(&block_date)
    .bind(&now)
    .bind(block_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub struct UpdateTimelineBlockInput {
    pub project_id: Option<i64>,
    pub block_date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub clear_times: bool,
    pub title: Option<String>,
}

pub async fn update_timeline_block(
    pool: &SqlitePool,
    user_id: i64,
    block_id: i64,
    input: UpdateTimelineBlockInput,
) -> Result<TimelineBlock, AppError> {
    let row = sqlx::query(
        "SELECT id, project_id, block_date, start_time, end_time, title
         FROM timeline_blocks
         WHERE id = ? AND user_id = ?",
    )
    .bind(block_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };

    let current_project_id: i64 = row.try_get("project_id")?;
    let current_date: String = row.try_get("block_date")?;
    let current_start: Option<String> = row.try_get("start_time")?;
    let current_end: Option<String> = row.try_get("end_time")?;
    let current_title: String = row.try_get("title")?;

    let project_id = match input.project_id {
        Some(pid) => {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT id FROM projects WHERE id = ? AND user_id = ?")
                    .bind(pid)
                    .bind(user_id)
                    .fetch_optional(pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::BadRequest(
                    "Selected project not found.".to_string(),
                ));
            }
            pid
        }
        None => current_project_id,
    };

    let block_date = match input.block_date {
        Some(ref d) => normalize_due_date(Some(d))
            .map_err(AppError::BadRequest)?
            .ok_or_else(|| AppError::BadRequest("Block date is required.".to_string()))?,
        None => current_date,
    };

    let (start_time, end_time) = if input.clear_times {
        (None, None)
    } else {
        let st = match input.start_time {
            Some(ref s) => normalize_due_time(Some(s)).map_err(AppError::BadRequest)?,
            None => current_start,
        };
        let et = match input.end_time {
            Some(ref e) => normalize_due_time(Some(e)).map_err(AppError::BadRequest)?,
            None => current_end,
        };
        (st, et)
    };

    let title = match input.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.chars().count() > 160 {
                return Err(AppError::BadRequest(
                    "Block focus note must be 160 characters or less.".to_string(),
                ));
            }
            trimmed
        }
        None => current_title,
    };

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE timeline_blocks
         SET project_id = ?, block_date = ?, start_time = ?, end_time = ?, title = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(project_id)
    .bind(&block_date)
    .bind(&start_time)
    .bind(&end_time)
    .bind(&title)
    .bind(&now)
    .bind(block_id)
    .bind(user_id)
    .execute(pool)
    .await?;

    let proj_row = sqlx::query("SELECT name, color FROM projects WHERE id = ? AND user_id = ?")
        .bind(project_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?;

    Ok(TimelineBlock {
        id: block_id,
        project_id,
        project_name: proj_row.try_get("name")?,
        project_color: proj_row.try_get("color")?,
        block_date,
        start_time,
        end_time,
        title,
    })
}

pub async fn delete_timeline_block(
    pool: &SqlitePool,
    user_id: i64,
    block_id: i64,
) -> Result<(), AppError> {
    let res = sqlx::query("DELETE FROM timeline_blocks WHERE id = ? AND user_id = ?")
        .bind(block_id)
        .bind(user_id)
        .execute(pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

fn calc_block_minutes(start: Option<&str>, end: Option<&str>) -> i64 {
    let (Some(s), Some(e)) = (start, end) else {
        return 0;
    };
    let (Ok(st), Ok(et)) = (
        NaiveTime::parse_from_str(s, "%H:%M"),
        NaiveTime::parse_from_str(e, "%H:%M"),
    ) else {
        return 0;
    };
    let diff = (et - st).num_minutes();
    if diff > 0 {
        diff
    } else {
        0
    }
}
