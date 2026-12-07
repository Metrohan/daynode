use std::env;
use std::str::FromStr;

use chrono_tz::Tz;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub default_timezone: String,
    pub cookie_secure: bool,
    pub session_days: i64,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_redirect_uri: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let host = env::var("DAYNODE_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = env::var("DAYNODE_PORT")
            .unwrap_or_else(|_| "8080".to_string())
            .parse::<u16>()
            .map_err(|e| format!("invalid DAYNODE_PORT: {e}"))?;

        let database_url = env::var("DAYNODE_DATABASE_URL")
            .unwrap_or_else(|_| "sqlite://./data/daynode.db?mode=rwc".to_string());

        let default_timezone =
            env::var("DAYNODE_DEFAULT_TIMEZONE").unwrap_or_else(|_| "Europe/Istanbul".to_string());
        Tz::from_str(&default_timezone)
            .map_err(|_| format!("invalid DAYNODE_DEFAULT_TIMEZONE: {default_timezone}"))?;

        let cookie_secure = env::var("DAYNODE_COOKIE_SECURE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let session_days = env::var("DAYNODE_SESSION_DAYS")
            .unwrap_or_else(|_| "30".to_string())
            .parse::<i64>()
            .map_err(|e| format!("invalid DAYNODE_SESSION_DAYS: {e}"))?
            .clamp(1, 365);

        let google_client_id = env::var("DAYNODE_GOOGLE_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let google_client_secret = env::var("DAYNODE_GOOGLE_CLIENT_SECRET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let google_redirect_uri = env::var("DAYNODE_GOOGLE_REDIRECT_URI")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Ok(Self {
            host,
            port,
            database_url,
            default_timezone,
            cookie_secure,
            session_days,
            google_client_id,
            google_client_secret,
            google_redirect_uri,
        })
    }

    pub fn google_oauth_configured(&self) -> bool {
        self.google_client_id.is_some()
            && self.google_client_secret.is_some()
            && self.google_redirect_uri.is_some()
    }

    pub fn test_default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 0,
            database_url: "sqlite::memory:".to_string(),
            default_timezone: "Europe/Istanbul".to_string(),
            cookie_secure: false,
            session_days: 30,
            google_client_id: None,
            google_client_secret: None,
            google_redirect_uri: None,
        }
    }
}
