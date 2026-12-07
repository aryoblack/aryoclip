//! Modular Social Media Auto Publisher subsystem for AryoClip.
//! Preserves existing Python clipping engine and SQLite database compatibility.

pub mod account_manager;
pub mod audit_logger;
pub mod background_scheduler;
pub mod credential_vault;
pub mod facebook_adapter;
pub mod media_manager;
pub mod migrations;
pub mod oauth_manager;
pub mod provider_traits;
pub mod publish_queue;
pub mod publisher_manager;
pub mod retry_manager;
pub mod status_monitor;
pub mod tiktok_adapter;
pub mod upload_worker;

use std::path::{Path, PathBuf};
use thiserror::Error;

/// Unified error type for the publisher subsystem.
#[derive(Debug, Error)]
pub enum PublisherError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("credential vault error: {0}")]
    Vault(String),

    #[error("oauth error: {0}")]
    OAuth(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("unsupported capability: {0}")]
    Unsupported(String),

    #[error("provider error ({kind:?}): {message}")]
    Provider {
        kind: provider_traits::ProviderErrorKind,
        message: String,
        code: Option<String>,
        retry_after_secs: Option<u64>,
        request_id: Option<String>,
    },

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type PublisherResult<T> = Result<T, PublisherError>;

/// Resolves the active SQLite database path inside `data_dir` matching `backend/config.py`.
pub fn resolve_db_path(data_dir: &Path) -> PathBuf {
    let legacy = data_dir.join("klipku.db");
    let primary = data_dir.join("aryoclip.db");
    if legacy.exists() && !primary.exists() {
        legacy
    } else {
        primary
    }
}

/// Returns current UTC timestamp in ISO-8601 format (`YYYY-MM-DDTHH:MM:SSZ`), matching `backend/db.py`.
pub fn utc_now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
