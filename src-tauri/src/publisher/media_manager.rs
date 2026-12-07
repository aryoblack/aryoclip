//! Safe media file validation, path traversal protection, and video metadata inspection.

use std::path::{Path, PathBuf};

use crate::publisher::provider_traits::MediaMetadata;
use crate::publisher::{PublisherError, PublisherResult};

pub const MAX_UPLOAD_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB hard ceiling
pub const ALLOWED_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "webm", "m4v"];

/// Validates that `raw_path` is an existing regular file with an allowed video extension
/// and optional containment within `allowed_roots` if provided.
pub fn validate_video_path(raw_path: &str, allowed_roots: &[PathBuf]) -> PublisherResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(PublisherError::Validation("video path cannot be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err(PublisherError::Validation("invalid NUL byte in video path".into()));
    }
    let candidate = Path::new(trimmed);
    for comp in candidate.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(PublisherError::Validation(
                "path traversal ('..') is not allowed in media paths".into(),
            ));
        }
    }

    let canonical = std::fs::canonicalize(candidate)
        .map_err(|e| PublisherError::Validation(format!("video file not accessible: {e}")))?;

    if !canonical.is_file() {
        return Err(PublisherError::Validation("video path must point to a regular file".into()));
    }

    if !allowed_roots.is_empty() {
        let mut inside_any = false;
        for root in allowed_roots {
            if let Ok(canon_root) = std::fs::canonicalize(root) {
                if canonical.starts_with(&canon_root) {
                    inside_any = true;
                    break;
                }
            }
        }
        if !inside_any {
            return Err(PublisherError::Validation(
                "video path is outside allowed media directories".into(),
            ));
        }
    }

    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(PublisherError::Validation(format!(
            "unsupported video extension '.{ext}'; allowed: {}",
            ALLOWED_VIDEO_EXTENSIONS.join(", ")
        )));
    }

    Ok(canonical)
}

pub fn inspect_video_file(path: &Path, duration_sec: Option<f64>) -> PublisherResult<MediaMetadata> {
    let meta = std::fs::metadata(path)?;
    let size = meta.len();
    if size == 0 {
        return Err(PublisherError::Validation("video file is empty (0 bytes)".into()));
    }
    if size > MAX_UPLOAD_BYTES {
        return Err(PublisherError::Validation(format!(
            "video file exceeds maximum upload size ({size} > {MAX_UPLOAD_BYTES} bytes)"
        )));
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "mp4".into());
    let mime_type = match ext.as_str() {
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => "video/mp4",
    }
    .to_string();

    Ok(MediaMetadata {
        file_path: path.to_string_lossy().to_string(),
        file_size_bytes: size,
        duration_sec,
        width: None,
        height: None,
        mime_type,
    })
}
