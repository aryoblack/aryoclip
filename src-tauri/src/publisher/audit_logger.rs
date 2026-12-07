//! Secret-redacting audit logger for publisher jobs, targets, and OAuth events.

use rusqlite::{params, Connection};

use crate::publisher::{utc_now_iso, PublisherResult};

/// Redacts Bearer tokens, query/form access_token/refresh_token/client_secret/code values,
/// and common Meta/TikTok token prefixes from strings before logging or returning to UI.
pub fn redact_secrets(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = input.to_string();

    // Redact Bearer <token>
    out = redact_after_prefix_ci(&out, "bearer ");
    // Redact common key=value or JSON "key":"value" secret fields
    for key in &[
        "access_token",
        "refresh_token",
        "client_secret",
        "authorization",
        "code_verifier",
        "code=",
        "appsecret_proof",
    ] {
        out = redact_kv_ci(&out, key);
    }
    // Redact Meta page/user tokens (EAA...) and TikTok tokens (act./rft.)
    for prefix in &["EAA", "act.", "rft."] {
        out = redact_token_prefix(&out, prefix);
    }
    out
}

fn redact_after_prefix_ci(text: &str, prefix_lower: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut result = String::with_capacity(text.len());
    let mut idx = 0;
    while let Some(pos) = lower[idx..].find(prefix_lower) {
        let abs = idx + pos;
        result.push_str(&text[idx..abs + prefix_lower.len()]);
        let rest = &text[abs + prefix_lower.len()..];
        let tok_len = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '&')
            .unwrap_or(rest.len());
        if tok_len >= 6 {
            result.push_str("[REDACTED]");
        } else {
            result.push_str(&rest[..tok_len]);
        }
        idx = abs + prefix_lower.len() + tok_len;
    }
    result.push_str(&text[idx..]);
    result
}

fn redact_kv_ci(text: &str, key_lower: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut result = String::with_capacity(text.len());
    let mut idx = 0;
    while let Some(pos) = lower[idx..].find(key_lower) {
        let abs = idx + pos;
        let after_key = abs + key_lower.len();
        result.push_str(&text[idx..after_key]);
        let rest = &text[after_key..];
        let trimmed_start = rest.trim_start_matches(|c: char| c == '"' || c == '\'' || c == ':' || c == '=' || c == ' ');
        let consumed_sep = rest.len() - trimmed_start.len();
        if consumed_sep > 0 || key_lower.ends_with('=') {
            result.push_str(&rest[..consumed_sep]);
            let val_len = trimmed_start
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '&' || c == ',' || c == '}')
                .unwrap_or(trimmed_start.len());
            if val_len > 0 {
                result.push_str("[REDACTED]");
                idx = after_key + consumed_sep + val_len;
                continue;
            }
        }
        idx = after_key;
    }
    result.push_str(&text[idx..]);
    result
}

fn redact_token_prefix(text: &str, prefix: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut idx = 0;
    while let Some(pos) = text[idx..].find(prefix) {
        let abs = idx + pos;
        result.push_str(&text[idx..abs]);
        let rest = &text[abs..];
        let tok_len = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '&' || c == ',')
            .unwrap_or(rest.len());
        if tok_len >= 12 {
            result.push_str("[REDACTED]");
        } else {
            result.push_str(&rest[..tok_len]);
        }
        idx = abs + tok_len;
    }
    result.push_str(&text[idx..]);
    result
}

pub fn write_log(
    conn: &Connection,
    job_id: Option<&str>,
    target_id: Option<&str>,
    level: &str,
    event_type: &str,
    message: &str,
    http_status: Option<i64>,
    provider_request_id: Option<&str>,
) -> PublisherResult<()> {
    let safe_msg = redact_secrets(message);
    let truncated: String = safe_msg.chars().take(1000).collect();
    conn.execute(
        "INSERT INTO publish_logs (id, job_id, target_id, level, event_type, message, http_status, provider_request_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            uuid::Uuid::new_v4().to_string(),
            job_id,
            target_id,
            level,
            event_type,
            truncated,
            http_status,
            provider_request_id,
            utc_now_iso(),
        ],
    )?;
    Ok(())
}
