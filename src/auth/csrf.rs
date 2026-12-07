use axum::http::HeaderMap;
use subtle::ConstantTimeEq;

use crate::error::AppError;

pub const CSRF_HEADER: &str = "x-csrf-token";

/// Constant-time verification of a CSRF token supplied via header or form field.
pub fn verify_csrf(expected: &str, provided: Option<&str>) -> Result<(), AppError> {
    let Some(token) = provided else {
        return Err(AppError::Forbidden("Missing CSRF token.".to_string()));
    };
    if token.is_empty() || expected.is_empty() {
        return Err(AppError::Forbidden("Invalid CSRF token.".to_string()));
    }
    let valid = bool::from(expected.as_bytes().ct_eq(token.as_bytes()));
    if valid {
        Ok(())
    } else {
        Err(AppError::Forbidden("Invalid CSRF token.".to_string()))
    }
}

pub fn extract_header_csrf(headers: &HeaderMap) -> Option<&str> {
    headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok())
}
