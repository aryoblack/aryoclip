//! Professional AI Quote Video Generator subsystem for AryoClip.
//!
//! Modular Rust architecture integrating seamlessly with AryoClip's Tauri v2 shell,
//! existing SQLite WAL database, OS Keyring AI credentials, bundled FFmpeg/FFprobe,
//! and bundled studio TrueType fonts without disrupting existing pipelines.

pub mod ai_service;
pub mod animation_service;
pub mod job_manager;
pub mod migrations;
pub mod models;
pub mod music_service;
pub mod render_service;
pub mod storyboard_service;
pub mod subtitle_service;
pub mod template_service;
pub mod visual_service;
pub mod voice_service;

use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Maximum imported media file size (500 MB) to protect memory/disk stability.
pub const MAX_MEDIA_FILE_BYTES: u64 = 500 * 1024 * 1024;
/// Maximum allowed quote video duration in seconds (5 minutes).
pub const MAX_DURATION_SECONDS: u32 = 300;
/// Minimum allowed quote video duration in seconds.
pub const MIN_DURATION_SECONDS: u32 = 5;

/// Allowed media extensions per media category.
pub const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
pub const ALLOWED_VIDEO_EXTS: &[&str] = &["mp4", "mov", "webm", "mkv"];
pub const ALLOWED_AUDIO_EXTS: &[&str] = &["mp3", "wav", "m4a", "aac", "ogg", "flac"];

/// Unified error type for the AI Quote Video Generator subsystem.
#[derive(Debug, Error)]
pub enum QuoteError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("cancelled: proses pembuatan video quote dibatalkan")]
    Cancelled,

    #[error("AI provider error: {0}")]
    AiProvider(String),

    #[error("media error: {0}")]
    Media(String),

    #[error("render error: {0}")]
    Render(String),

    #[error("security error: {0}")]
    Security(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type QuoteResult<T> = Result<T, QuoteError>;

/// Resolves the active SQLite database path inside `data_dir`, matching `backend/config.py` and `thumbnail`.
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

/// Sanitizes a filename component so it cannot escape its parent directory.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "quote_video".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Validates a user-supplied file path against path traversal, verifies existence,
/// checks extension against `allowed_exts`, and enforces `MAX_MEDIA_FILE_BYTES`.
pub fn validate_media_file(raw_path: &str, allowed_exts: &[&str]) -> QuoteResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(QuoteError::Validation("Path file media tidak boleh kosong".into()));
    }
    if trimmed.contains('\0') {
        return Err(QuoteError::Security("Path mengandung karakter null yang tidak valid".into()));
    }
    let path = PathBuf::from(trimmed);
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(QuoteError::Security(
                "Path traversal ('..') tidak diizinkan untuk keamanan".into(),
            ));
        }
    }
    if !path.is_file() {
        return Err(QuoteError::NotFound(format!("File media tidak ditemukan: {trimmed}")));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed_exts.iter().any(|allowed| *allowed == ext) {
        return Err(QuoteError::Validation(format!(
            "Ekstensi file '.{ext}' tidak didukung. Format valid: {}",
            allowed_exts.join(", ")
        )));
    }
    let meta = std::fs::metadata(&path)?;
    if meta.len() == 0 {
        return Err(QuoteError::Validation("File media kosong (0 bytes)".into()));
    }
    if meta.len() > MAX_MEDIA_FILE_BYTES {
        return Err(QuoteError::Validation(format!(
            "Ukuran file melebihi batas maksimum {} MB",
            MAX_MEDIA_FILE_BYTES / (1024 * 1024)
        )));
    }
    Ok(path)
}

/// Validates and clamps duration seconds.
pub fn validate_duration(duration_s: u32) -> QuoteResult<u32> {
    if !(MIN_DURATION_SECONDS..=MAX_DURATION_SECONDS).contains(&duration_s) {
        return Err(QuoteError::Validation(format!(
            "Durasi harus antara {MIN_DURATION_SECONDS} dan {MAX_DURATION_SECONDS} detik"
        )));
    }
    Ok(duration_s)
}

/// Resolves bundled `ffprobe` executable path from `engine_dir`, falling back to system PATH.
pub fn resolve_ffprobe_bin(engine_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let bundled = engine_dir.join("bin").join(exe);
    if bundled.is_file() {
        return bundled;
    }
    PathBuf::from(exe)
}

/// Resolves bundled `ffmpeg` executable path from `engine_dir`, falling back to system PATH.
pub fn resolve_ffmpeg_bin(engine_dir: &Path) -> PathBuf {
    crate::thumbnail::frame_extractor::resolve_ffmpeg_bin(engine_dir)
}
