use std::str::FromStr;

use chrono::{NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;

/// Return today's calendar date in the user's configured timezone (fallback: Europe/Istanbul).
pub fn today_in_tz(tz_name: &str) -> NaiveDate {
    let tz = Tz::from_str(tz_name).unwrap_or(chrono_tz::Europe::Istanbul);
    Utc::now().with_timezone(&tz).date_naive()
}

pub fn today_str_in_tz(tz_name: &str) -> String {
    today_in_tz(tz_name).format("%Y-%m-%d").to_string()
}

/// Validate an optional YYYY-MM-DD date string. Empty strings become None.
pub fn normalize_due_date(input: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = input.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let parsed = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| "Invalid due date format (expected YYYY-MM-DD).".to_string())?;
    Ok(Some(parsed.format("%Y-%m-%d").to_string()))
}

/// Validate an optional HH:MM time string. Empty strings become None.
pub fn normalize_due_time(input: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = input.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let parsed = NaiveTime::parse_from_str(raw, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(raw, "%H:%M:%S"))
        .map_err(|_| "Invalid due time format (expected HH:MM).".to_string())?;
    Ok(Some(parsed.format("%H:%M").to_string()))
}
