//! Professional AI Thumbnail Generator subsystem for AryoClip.
//!
//! Modular Rust architecture integrating seamlessly with AryoClip's Tauri desktop shell,
//! existing SQLite WAL database, OS keyring AI credentials, bundled FFmpeg/FFprobe,
//! and bundled studio TrueType fonts without disrupting existing clipping pipelines.

pub mod ai_provider;
pub mod composition;
pub mod enhancement;
pub mod frame_extractor;
pub mod manager;
pub mod migrations;
pub mod models;
pub mod presets;
pub mod quality_control;
pub mod renderer;
pub mod typography;
pub mod variations;

use std::path::{Path, PathBuf};
use thiserror::Error;

/// Unified error type for the AI Thumbnail Generator subsystem.
#[derive(Debug, Error)]
pub enum ThumbnailError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("cancelled: proses pembuatan thumbnail dibatalkan")]
    Cancelled,

    #[error("AI provider error: {0}")]
    AiProvider(String),

    #[error("frame extraction error: {0}")]
    Media(String),

    #[error("image processing error: {0}")]
    Image(#[from] image::ImageError),

    #[error("font rendering error: {0}")]
    Font(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type ThumbnailResult<T> = Result<T, ThumbnailError>;

/// Resolves the active SQLite database path inside `data_dir`, matching `backend/config.py` and `publisher`.
pub fn resolve_db_path(data_dir: &Path) -> PathBuf {
    let legacy = data_dir.join("klipku.db");
    let primary = data_dir.join("aryoclip.db");
    if legacy.exists() && !primary.exists() {
        legacy
    } else {
        primary
    }
}

/// Returns current UTC timestamp in ISO-8601 format (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn utc_now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
