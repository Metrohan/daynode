use chrono::{Datelike, Duration, NaiveDate, Utc, Weekday};
use sqlx::{Row, SqlitePool};

use crate::domain::time::normalize_due_date;
use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct RecurrenceRule {
    pub id: i64,
    pub frequency: String,
    pub interval_value: i64,
    pub weekdays: Option<String>,
    pub day_of_month: Option<i64>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RecurrenceInput {
    pub frequency: String,
    pub interval_value: i64,
    pub weekdays: Option<String>,
    pub end_date: Option<String>,
}

impl RecurrenceRule {
    pub fn label(&self) -> String {
        match (self.frequency.as_str(), self.interval_value) {
            ("daily", 1) => "Daily".to_string(),
            ("daily" | "custom_days", n) => format!("Every {n} days"),
            ("weekly", 1) => match self.weekdays.as_deref().filter(|s| !s.is_empty()) {
                Some(days) => format!("Weekly ({days})"),
                None => "Weekly".to_string(),
            },
            ("weekly" | "custom_weeks", n) => format!("Every {n} weeks"),
            ("monthly", 1) => "Monthly".to_string(),
            ("monthly" | "custom_months", n) => format!("Every {n} months"),
            _ => "Recurring".to_string(),
        }
    }
}

/// Compute the next occurrence date strictly after `base_date` without any background scheduler.
/// Returns `None` if `end_date` is set and the computed next date exceeds it.
pub fn next_due_date(rule: &RecurrenceRule, base_date: NaiveDate) -> Option<NaiveDate> {
    let interval = rule.interval_value.max(1);

    let candidate = match rule.frequency.as_str() {
        "daily" | "custom_days" => base_date.checked_add_signed(Duration::days(interval))?,
        "weekly" | "custom_weeks" => {
            let parsed_days = rule
                .weekdays
                .as_deref()
                .map(parse_weekdays)
                .unwrap_or_default();

            if parsed_days.is_empty() {
                base_date.checked_add_signed(Duration::weeks(interval))?
            } else {
                next_weekday_occurrence(base_date, &parsed_days, interval)?
            }
        }
        "monthly" | "custom_months" => {
            let target_day = rule
                .day_of_month
                .map(|d| d.clamp(1, 31) as u32)
                .unwrap_or_else(|| base_date.day());
            add_months_clamped(base_date, interval as u32, target_day)?
        }
        _ => return None,
    };

    if let Some(end_str) = rule.end_date.as_deref().filter(|s| !s.is_empty()) {
        if let Ok(end) = NaiveDate::parse_from_str(end_str, "%Y-%m-%d") {
            if candidate > end {
                return None;
            }
        }
    }

    Some(candidate)
}

fn next_weekday_occurrence(
    base_date: NaiveDate,
    weekdays: &[Weekday],
    interval_weeks: i64,
) -> Option<NaiveDate> {
    let base_dow = base_date.weekday().num_days_from_monday();
    let mut offsets: Vec<u32> = weekdays.iter().map(|w| w.num_days_from_monday()).collect();
    offsets.sort_unstable();
    offsets.dedup();

    // Check if there is another target weekday later in the same Mon..Sun week.
    if let Some(&next_dow) = offsets.iter().find(|&&d| d > base_dow) {
        let delta = i64::from(next_dow - base_dow);
        return base_date.checked_add_signed(Duration::days(delta));
    }

    // Otherwise jump `interval_weeks` weeks from the start of base_date's week and pick the earliest weekday.
    let monday = base_date.checked_sub_signed(Duration::days(i64::from(base_dow)))?;
    let target_monday = monday.checked_add_signed(Duration::weeks(interval_weeks))?;
    let first_dow = *offsets.first()?;
    target_monday.checked_add_signed(Duration::days(i64::from(first_dow)))
}

fn add_months_clamped(base: NaiveDate, months_to_add: u32, target_day: u32) -> Option<NaiveDate> {
    let total_months =
        (base.year() as i64) * 12 + i64::from(base.month0()) + i64::from(months_to_add);
    let year = (total_months / 12) as i32;
    let month = (total_months % 12) as u32 + 1;
    let max_day = days_in_month(year, month);
    let day = target_day.min(max_day);
    NaiveDate::from_ymd_opt(year, month, day)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_y, next_m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_of_next = NaiveDate::from_ymd_opt(next_y, next_m, 1);
    let first_of_curr = NaiveDate::from_ymd_opt(year, month, 1);
    match (first_of_next, first_of_curr) {
        (Some(n), Some(c)) => (n - c).num_days() as u32,
        _ => 28,
    }
}

pub fn parse_weekdays(raw: &str) -> Vec<Weekday> {
    let mut days = Vec::new();
    for tok in raw.split(',') {
        let w = match tok.trim().to_ascii_lowercase().as_str() {
            "mon" | "monday" => Some(Weekday::Mon),
            "tue" | "tuesday" => Some(Weekday::Tue),
            "wed" | "wednesday" => Some(Weekday::Wed),
            "thu" | "thursday" => Some(Weekday::Thu),
            "fri" | "friday" => Some(Weekday::Fri),
            "sat" | "saturday" => Some(Weekday::Sat),
            "sun" | "sunday" => Some(Weekday::Sun),
            _ => None,
        };
        if let Some(day) = w {
            if !days.contains(&day) {
                days.push(day);
            }
        }
    }
    days
}

pub async fn get_recurrence_rule(
    pool: &SqlitePool,
    user_id: i64,
    rule_id: i64,
) -> Result<Option<RecurrenceRule>, AppError> {
    let row = sqlx::query(
        "SELECT id, frequency, interval_value, weekdays, day_of_month, end_date
         FROM recurrence_rules
         WHERE id = ? AND user_id = ?",
    )
    .bind(rule_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(RecurrenceRule {
        id: row.try_get("id")?,
        frequency: row.try_get("frequency")?,
        interval_value: row.try_get("interval_value")?,
        weekdays: row.try_get("weekdays")?,
        day_of_month: row.try_get("day_of_month")?,
        end_date: row.try_get("end_date")?,
    }))
}

pub async fn create_recurrence_rule(
    pool: &SqlitePool,
    user_id: i64,
    input: &RecurrenceInput,
    due_date: Option<&str>,
) -> Result<Option<i64>, AppError> {
    let freq = input.frequency.trim();
    if freq.is_empty() || freq == "none" {
        return Ok(None);
    }

    if !matches!(
        freq,
        "daily" | "weekly" | "monthly" | "custom_days" | "custom_weeks" | "custom_months"
    ) {
        return Err(AppError::BadRequest(
            "Invalid recurrence frequency.".to_string(),
        ));
    }

    let interval = input.interval_value.clamp(1, 365);
    let end_date = normalize_due_date(input.end_date.as_deref()).map_err(AppError::BadRequest)?;
    let weekdays = input
        .weekdays
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let day_of_month = if matches!(freq, "monthly" | "custom_months") {
        due_date
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
            .map(|d| i64::from(d.day()))
    } else {
        None
    };

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "INSERT INTO recurrence_rules (user_id, frequency, interval_value, weekdays, day_of_month, end_date, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(freq)
    .bind(interval)
    .bind(weekdays)
    .bind(day_of_month)
    .bind(end_date)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(Some(res.last_insert_rowid()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(
        freq: &str,
        interval: i64,
        weekdays: Option<&str>,
        dom: Option<i64>,
        end: Option<&str>,
    ) -> RecurrenceRule {
        RecurrenceRule {
            id: 1,
            frequency: freq.to_string(),
            interval_value: interval,
            weekdays: weekdays.map(str::to_string),
            day_of_month: dom,
            end_date: end.map(str::to_string),
        }
    }

    #[test]
    fn daily_and_custom_days() {
        let base = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        assert_eq!(
            next_due_date(&rule("daily", 1, None, None, None), base),
            NaiveDate::from_ymd_opt(2026, 3, 11)
        );
        assert_eq!(
            next_due_date(&rule("custom_days", 5, None, None, None), base),
            NaiveDate::from_ymd_opt(2026, 3, 15)
        );
    }

    #[test]
    fn weekly_with_weekdays() {
        // 2026-12-07 is Monday.
        let mon = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let r = rule("weekly", 1, Some("mon,wed,fri"), None, None);
        assert_eq!(next_due_date(&r, mon), NaiveDate::from_ymd_opt(2026, 12, 9)); // Wed
        let fri = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        assert_eq!(
            next_due_date(&r, fri),
            NaiveDate::from_ymd_opt(2026, 12, 14)
        ); // Next Mon
    }

    #[test]
    fn monthly_clamps_short_months_and_leap_years() {
        let jan31_non_leap = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        let r = rule("monthly", 1, None, Some(31), None);
        assert_eq!(
            next_due_date(&r, jan31_non_leap),
            NaiveDate::from_ymd_opt(2026, 2, 28)
        );

        let jan31_leap = NaiveDate::from_ymd_opt(2028, 1, 31).unwrap();
        assert_eq!(
            next_due_date(&r, jan31_leap),
            NaiveDate::from_ymd_opt(2028, 2, 29)
        );
    }

    #[test]
    fn end_date_stops_recurrence() {
        let base = NaiveDate::from_ymd_opt(2026, 5, 10).unwrap();
        let r = rule("daily", 1, None, None, Some("2026-05-10"));
        assert_eq!(next_due_date(&r, base), None);
    }
}
