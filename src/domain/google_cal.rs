use std::str::FromStr;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, SqlitePool};

use crate::config::Config;
use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCalendarEvent {
    pub external_id: String,
    pub title: String,
    pub description: String,
    pub event_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub is_all_day: bool,
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct GoogleEventsList {
    #[serde(default)]
    items: Vec<GoogleEventItem>,
}

#[derive(Deserialize)]
struct GoogleEventItem {
    id: String,
    status: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    start: Option<GoogleEventDateTime>,
    end: Option<GoogleEventDateTime>,
}

#[derive(Deserialize)]
struct GoogleEventDateTime {
    date: Option<String>,
    #[serde(rename = "dateTime")]
    date_time: Option<String>,
}

#[derive(Deserialize)]
struct GoogleCreatedEvent {
    id: String,
}

pub fn build_google_oauth_url(config: &Config, state_token: &str) -> Result<String, AppError> {
    let client_id = config
        .google_client_id
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 is not configured.".to_string()))?;
    let redirect_uri = config
        .google_redirect_uri
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 redirect URI missing.".to_string()))?;

    let scope = "https://www.googleapis.com/auth/calendar.events";
    Ok(format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(scope),
        url_encode(state_token),
    ))
}

pub async fn exchange_google_code(
    pool: &SqlitePool,
    config: &Config,
    user_id: i64,
    code: &str,
) -> Result<i64, AppError> {
    let client_id = config
        .google_client_id
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 is not configured.".to_string()))?;
    let client_secret = config
        .google_client_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 secret missing.".to_string()))?;
    let redirect_uri = config
        .google_redirect_uri
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 redirect URI missing.".to_string()))?;

    let client = http_client()?;
    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", code),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("google token exchange failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadRequest(
            "Google OAuth2 token exchange was rejected.".to_string(),
        ));
    }

    let token: GoogleTokenResponse = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("invalid google token response: {e}")))?;

    let now = Utc::now();
    let expires_at = (now + Duration::seconds(token.expires_in.unwrap_or(3500))).to_rfc3339();
    let now_str = now.to_rfc3339();

    let res = sqlx::query(
        "INSERT INTO calendar_connections
            (user_id, provider, label, calendar_id, access_token, refresh_token, token_expires_at, created_at, updated_at)
         VALUES (?, 'google_oauth', 'Google Calendar', 'primary', ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(&token.access_token)
    .bind(&token.refresh_token)
    .bind(&expires_at)
    .bind(&now_str)
    .bind(&now_str)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}

pub async fn sync_connection(
    pool: &SqlitePool,
    config: &Config,
    user_id: i64,
    conn_id: i64,
    tz_name: &str,
) -> Result<usize, AppError> {
    let row = sqlx::query(
        "SELECT id, provider, calendar_id, ics_url, access_token, refresh_token, token_expires_at
         FROM calendar_connections
         WHERE id = ? AND user_id = ?",
    )
    .bind(conn_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::NotFound);
    };

    let provider: String = row.try_get("provider")?;
    let events = if provider == "ics" {
        let ics_url: String = row
            .try_get::<Option<String>, _>("ics_url")?
            .ok_or_else(|| AppError::BadRequest("ICS URL is missing.".to_string()))?;
        let client = http_client()?;
        let body = client
            .get(&ics_url)
            .send()
            .await
            .map_err(|e| AppError::BadRequest(format!("Failed to fetch ICS feed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::BadRequest(format!("ICS feed returned error: {e}")))?
            .text()
            .await
            .map_err(|e| AppError::BadRequest(format!("Failed reading ICS feed: {e}")))?;
        parse_ics_events(&body, tz_name)
    } else {
        let access_token = ensure_valid_google_token(pool, config, conn_id, &row).await?;
        let calendar_id: String = row.try_get("calendar_id")?;
        fetch_google_events(&access_token, &calendar_id, tz_name).await?
    };

    let source = if provider == "ics" { "ics" } else { "google" };
    let count = upsert_synced_events(pool, user_id, conn_id, source, &events).await?;

    let now = Utc::now().to_rfc3339();
    sqlx::query("UPDATE calendar_connections SET last_synced_at = ?, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&now)
        .bind(conn_id)
        .execute(pool)
        .await?;

    Ok(count)
}

#[allow(clippy::too_many_arguments)]
pub async fn push_event_to_google(
    pool: &SqlitePool,
    config: &Config,
    user_id: i64,
    title: &str,
    description: &str,
    event_date: &str,
    start_time: Option<&str>,
    end_time: Option<&str>,
    tz_name: &str,
) -> Result<Option<(i64, String)>, AppError> {
    let row = sqlx::query(
        "SELECT id, calendar_id, access_token, refresh_token, token_expires_at
         FROM calendar_connections
         WHERE user_id = ? AND provider = 'google_oauth'
         ORDER BY id ASC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let conn_id: i64 = row.try_get("id")?;
    let calendar_id: String = row.try_get("calendar_id")?;
    let access_token = ensure_valid_google_token(pool, config, conn_id, &row).await?;

    let payload = if let Some(st) = start_time {
        let et = end_time.unwrap_or(st);
        json!({
            "summary": title,
            "description": description,
            "start": { "dateTime": format!("{event_date}T{st}:00"), "timeZone": tz_name },
            "end": { "dateTime": format!("{event_date}T{et}:00"), "timeZone": tz_name }
        })
    } else {
        let end_date = NaiveDate::parse_from_str(event_date, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.succ_opt())
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| event_date.to_string());
        json!({
            "summary": title,
            "description": description,
            "start": { "date": event_date },
            "end": { "date": end_date }
        })
    };

    let client = http_client()?;
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events",
        url_encode(&calendar_id)
    );
    let resp = client
        .post(&url)
        .bearer_auth(&access_token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("google push failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadRequest(
            "Google Calendar rejected the event creation request.".to_string(),
        ));
    }

    let created: GoogleCreatedEvent = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("invalid google event response: {e}")))?;

    Ok(Some((conn_id, created.id)))
}

async fn ensure_valid_google_token(
    pool: &SqlitePool,
    config: &Config,
    conn_id: i64,
    row: &sqlx::sqlite::SqliteRow,
) -> Result<String, AppError> {
    let access_token: Option<String> = row.try_get("access_token")?;
    let expires_at: Option<String> = row.try_get("token_expires_at")?;
    let now_plus_margin = (Utc::now() + Duration::seconds(60)).to_rfc3339();

    if let (Some(tok), Some(exp)) = (access_token.as_deref(), expires_at.as_deref()) {
        if exp > now_plus_margin.as_str() {
            return Ok(tok.to_string());
        }
    }

    let refresh_token: String = row
        .try_get::<Option<String>, _>("refresh_token")?
        .ok_or_else(|| {
            AppError::BadRequest("Google refresh token missing; please reconnect.".to_string())
        })?;
    let client_id = config
        .google_client_id
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 client ID missing.".to_string()))?;
    let client_secret = config
        .google_client_secret
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("Google OAuth2 secret missing.".to_string()))?;

    let client = http_client()?;
    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("refresh_token", refresh_token.as_str()),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("google token refresh failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadRequest(
            "Google token refresh failed; please reconnect your account.".to_string(),
        ));
    }

    let token: GoogleTokenResponse = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("invalid google refresh response: {e}")))?;

    let new_exp = (Utc::now() + Duration::seconds(token.expires_in.unwrap_or(3500))).to_rfc3339();
    let now_str = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE calendar_connections SET access_token = ?, token_expires_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&token.access_token)
    .bind(&new_exp)
    .bind(&now_str)
    .bind(conn_id)
    .execute(pool)
    .await?;

    Ok(token.access_token)
}

async fn fetch_google_events(
    access_token: &str,
    calendar_id: &str,
    tz_name: &str,
) -> Result<Vec<ParsedCalendarEvent>, AppError> {
    let time_min = (Utc::now() - Duration::days(30)).to_rfc3339();
    let time_max = (Utc::now() + Duration::days(90)).to_rfc3339();
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events?singleEvents=true&orderBy=startTime&maxResults=250&timeMin={}&timeMax={}",
        url_encode(calendar_id),
        url_encode(&time_min),
        url_encode(&time_max),
    );

    let client = http_client()?;
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("google events fetch failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadRequest(
            "Failed to fetch events from Google Calendar.".to_string(),
        ));
    }

    let list: GoogleEventsList = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(format!("invalid google events payload: {e}")))?;

    let tz = Tz::from_str(tz_name).unwrap_or(chrono_tz::Europe::Istanbul);
    let mut out = Vec::new();
    for item in list.items {
        if item.status.as_deref() == Some("cancelled") {
            continue;
        }
        let Some(start) = item.start else { continue };
        let (event_date, start_time, is_all_day) = if let Some(d) = start.date {
            (d, None, true)
        } else if let Some(dt_str) = start.date_time {
            if let Ok(dt) = DateTime::parse_from_rfc3339(&dt_str) {
                let local = dt.with_timezone(&tz);
                (
                    local.format("%Y-%m-%d").to_string(),
                    Some(local.format("%H:%M").to_string()),
                    false,
                )
            } else {
                continue;
            }
        } else {
            continue;
        };

        let end_time = item
            .end
            .and_then(|e| e.date_time)
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|dt| dt.with_timezone(&tz).format("%H:%M").to_string());

        out.push(ParsedCalendarEvent {
            external_id: item.id,
            title: item
                .summary
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "(No title)".to_string()),
            description: item.description.unwrap_or_default(),
            event_date,
            start_time,
            end_time,
            is_all_day,
        });
    }

    Ok(out)
}

pub async fn upsert_synced_events(
    pool: &SqlitePool,
    user_id: i64,
    conn_id: i64,
    source: &str,
    events: &[ParsedCalendarEvent],
) -> Result<usize, AppError> {
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await?;

    for ev in events {
        sqlx::query(
            "INSERT INTO calendar_events
                (user_id, connection_id, external_id, title, description, event_date, start_time, end_time, is_all_day, source, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(user_id, connection_id, external_id) WHERE external_id IS NOT NULL
             DO UPDATE SET
                title = excluded.title,
                description = excluded.description,
                event_date = excluded.event_date,
                start_time = excluded.start_time,
                end_time = excluded.end_time,
                is_all_day = excluded.is_all_day,
                updated_at = excluded.updated_at",
        )
        .bind(user_id)
        .bind(conn_id)
        .bind(&ev.external_id)
        .bind(&ev.title)
        .bind(&ev.description)
        .bind(&ev.event_date)
        .bind(&ev.start_time)
        .bind(&ev.end_time)
        .bind(if ev.is_all_day { 1 } else { 0 })
        .bind(source)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(events.len())
}

/// Lightweight RFC 5545 ICS parser for VEVENT blocks (handles line unfolding, DATE, and UTC/local DATETIME).
pub fn parse_ics_events(ics_text: &str, tz_name: &str) -> Vec<ParsedCalendarEvent> {
    let tz = Tz::from_str(tz_name).unwrap_or(chrono_tz::Europe::Istanbul);

    // Unfold RFC 5545 continuation lines (CRLF or LF followed by space/tab).
    let mut unfolded: Vec<String> = Vec::new();
    for raw_line in ics_text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = unfolded.last_mut() {
                last.push_str(rest);
            }
        } else {
            unfolded.push(line.to_string());
        }
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut description = String::new();
    let mut dtstart = String::new();
    let mut dtend = String::new();

    for line in unfolded {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            uid.clear();
            summary.clear();
            description.clear();
            dtstart.clear();
            dtend.clear();
            continue;
        }
        if line == "END:VEVENT" && in_event {
            in_event = false;
            if let Some((event_date, start_time, is_all_day)) = parse_ics_dt(&dtstart, tz) {
                let end_time = if is_all_day {
                    None
                } else {
                    parse_ics_dt(&dtend, tz).and_then(|(_, t, _)| t)
                };
                let ext_id = if uid.is_empty() {
                    format!("{event_date}-{}", summary.trim())
                } else {
                    uid.clone()
                };
                events.push(ParsedCalendarEvent {
                    external_id: ext_id,
                    title: if summary.trim().is_empty() {
                        "(No title)".to_string()
                    } else {
                        unescape_ics(&summary)
                    },
                    description: unescape_ics(&description),
                    event_date,
                    start_time,
                    end_time,
                    is_all_day,
                });
            }
            continue;
        }
        if !in_event {
            continue;
        }

        if let Some((key_part, val)) = line.split_once(':') {
            let key = key_part.split(';').next().unwrap_or(key_part);
            match key {
                "UID" => uid = val.trim().to_string(),
                "SUMMARY" => summary = val.trim().to_string(),
                "DESCRIPTION" => description = val.trim().to_string(),
                "DTSTART" => dtstart = val.trim().to_string(),
                "DTEND" => dtend = val.trim().to_string(),
                _ => {}
            }
        }
    }

    events
}

fn parse_ics_dt(raw: &str, tz: Tz) -> Option<(String, Option<String>, bool)> {
    let val = raw.trim();
    if val.len() == 8 && val.chars().all(|c| c.is_ascii_digit()) {
        let d = NaiveDate::parse_from_str(val, "%Y%m%d").ok()?;
        return Some((d.format("%Y-%m-%d").to_string(), None, true));
    }
    if let Some(stripped) = val.strip_suffix('Z') {
        let ndt = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        let utc_dt = DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc);
        let local = utc_dt.with_timezone(&tz);
        return Some((
            local.format("%Y-%m-%d").to_string(),
            Some(local.format("%H:%M").to_string()),
            false,
        ));
    }
    if val.len() == 15 {
        let ndt = NaiveDateTime::parse_from_str(val, "%Y%m%dT%H%M%S").ok()?;
        return Some((
            ndt.format("%Y-%m-%d").to_string(),
            Some(ndt.format("%H:%M").to_string()),
            false,
        ));
    }
    None
}

fn unescape_ics(s: &str) -> String {
    s.replace("\\n", "\n")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
}

fn http_client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .timeout(StdDuration::from_secs(15))
        .user_agent("daynode/0.1")
        .build()
        .map_err(|e| AppError::Internal(format!("http client init failed: {e}")))
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_day_and_utc_ics_events() {
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
UID:evt-1@google.com
SUMMARY:Lab Meeting
DTSTART:20261210T110000Z
DTEND:20261210T123000Z
DESCRIPTION:Weekly sync\\nBring slides
END:VEVENT
BEGIN:VEVENT
UID:evt-2@google.com
SUMMARY:Thesis
  Deadline
DTSTART;VALUE=DATE:20261215
END:VEVENT
END:VCALENDAR";

        let events = parse_ics_events(ics, "Europe/Istanbul");
        assert_eq!(events.len(), 2);

        // Europe/Istanbul is UTC+3 -> 11:00Z becomes 14:00.
        assert_eq!(events[0].external_id, "evt-1@google.com");
        assert_eq!(events[0].event_date, "2026-12-10");
        assert_eq!(events[0].start_time.as_deref(), Some("14:00"));
        assert_eq!(events[0].end_time.as_deref(), Some("15:30"));
        assert!(!events[0].is_all_day);

        // Folded summary + all-day date.
        assert_eq!(events[1].title, "Thesis Deadline");
        assert_eq!(events[1].event_date, "2026-12-15");
        assert!(events[1].is_all_day);
    }
}
