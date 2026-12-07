//! AI Quote Background Generator subsystem for AryoClip.
//!
//! Modular Rust architecture integrating with AryoClip's Tauri v2 shell,
//! existing SQLite WAL database, OS Keyring credentials, and bundled FFmpeg/FFprobe.

pub mod asset_manager;
pub mod commands;
pub mod loop_engine;
pub mod migrations;
pub mod models;
pub mod motion_engine;
pub mod prompt_engine;
pub mod providers;
pub mod repository;
pub mod scene_generator;
pub mod service;

use std::path::{Component, Path, PathBuf};
use thiserror::Error;

pub const MAX_BG_FILE_BYTES: u64 = 500 * 1024 * 1024;
pub const ALLOWED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
pub const ALLOWED_VIDEO_EXTS: &[&str] = &["mp4", "mov", "webm", "mkv"];

#[derive(Debug, Error)]
pub enum BgError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("cancelled: proses pembuatan background dibatalkan")]
    Cancelled,

    #[error("provider error: {0}")]
    Provider(String),

    #[error("media error: {0}")]
    Media(String),

    #[error("security error: {0}")]
    Security(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type BgResult<T> = Result<T, BgError>;

pub fn resolve_db_path(data_dir: &Path) -> PathBuf {
    let legacy = data_dir.join("klipku.db");
    let primary = data_dir.join("aryoclip.db");
    if legacy.exists() && !primary.exists() {
        legacy
    } else {
        primary
    }
}

pub fn utc_now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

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
        "bg_video".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

pub fn resolve_ffmpeg_bin(engine_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let bundled = engine_dir.join("bin").join(exe);
    if bundled.is_file() {
        return bundled;
    }
    PathBuf::from(exe)
}

pub fn resolve_ffprobe_bin(engine_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let bundled = engine_dir.join("bin").join(exe);
    if bundled.is_file() {
        return bundled;
    }
    PathBuf::from(exe)
}

pub fn validate_media_file(raw_path: &str, allowed_exts: &[&str]) -> BgResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(BgError::Validation("Path file tidak boleh kosong".into()));
    }
    if trimmed.contains('\0') {
        return Err(BgError::Security("Path tidak valid (null byte)".into()));
    }
    let path = PathBuf::from(trimmed);
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(BgError::Security("Path traversal tidak diizinkan".into()));
        }
    }
    if !path.is_file() {
        return Err(BgError::NotFound(format!(
            "File tidak ditemukan: {}",
            path.display()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed_exts.iter().any(|&a| a == ext) {
        return Err(BgError::Validation(format!(
            "Ekstensi '.{ext}' tidak didukung"
        )));
    }
    let meta = std::fs::metadata(&path)?;
    if meta.len() == 0 {
        return Err(BgError::Validation("File media kosong (0 bytes)".into()));
    }
    if meta.len() > MAX_BG_FILE_BYTES {
        return Err(BgError::Validation("Ukuran file melebihi batas 500 MB".into()));
    }
    Ok(path)
}
