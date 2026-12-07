//! Video metadata reader & smart candidate frame extractor.
//!
//! Uses bundled `ffmpeg` to sample candidate frames from clipped/source videos and scores
//! each frame in Rust by sharpness (Laplacian variance), exposure balance, contrast,
//! and face/focal coordinates from AryoClip's `crop_tracks` table.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use image::{DynamicImage, GenericImageView};
use rusqlite::{params, Connection};

use crate::thumbnail::models::{CandidateFrame, ClipContext};
use crate::thumbnail::{ThumbnailError, ThumbnailResult};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Loads clip metadata, session metadata, transcript excerpt, and face tracking focal points from SQLite.
pub fn load_clip_context(conn: &Connection, video_id: &str) -> ThumbnailResult<ClipContext> {
    // First try matching `clips.id = video_id`; if not found, try latest done clip of `sessions.id = video_id`.
    let row_opt = conn
        .query_row(
            r#"
            SELECT c.id, c.session_id, c.rank, c.hook_title, COALESCE(s.title, ''),
                   COALESCE(c.reason, ''), COALESCE(c.social_caption, ''),
                   c.start_s, c.end_s, c.peak_s, COALESCE(s.duration_s, 0.0),
                   COALESCE(s.width, 1280), COALESCE(s.height, 720),
                   c.format, COALESCE(c.output_path, ''), COALESCE(s.source_path, ''),
                   c.thumb_path, COALESCE(tr.words, '[]'), COALESCE(ct.path, '')
            FROM clips c
            JOIN sessions s ON s.id = c.session_id
            LEFT JOIN transcripts tr ON tr.session_id = c.session_id
            LEFT JOIN crop_tracks ct ON ct.clip_id = c.id
            WHERE c.id = ?1 OR c.session_id = ?1
            ORDER BY CASE WHEN c.id = ?1 THEN 0 ELSE 1 END,
                     CASE WHEN c.status = 'done' THEN 0 ELSE 1 END,
                     c.score_total DESC
            LIMIT 1
            "#,
            params![video_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, f64>(7)?,
                    r.get::<_, f64>(8)?,
                    r.get::<_, Option<f64>>(9)?,
                    r.get::<_, f64>(10)?,
                    r.get::<_, i64>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, String>(14)?,
                    r.get::<_, String>(15)?,
                    r.get::<_, Option<String>>(16)?,
                    r.get::<_, String>(17)?,
                    r.get::<_, String>(18)?,
                ))
            },
        )
        .ok();

    let Some((
        clip_id,
        session_id,
        rank,
        hook_title,
        session_title,
        reason,
        social_caption,
        start_s,
        end_s,
        peak_s,
        session_dur,
        width,
        height,
        format,
        output_path,
        source_path,
        existing_thumb_path,
        words_json,
        crop_path_json,
    )) = row_opt
    else {
        return Err(ThumbnailError::NotFound(format!(
            "Klip atau sesi video '{video_id}' tidak ditemukan di database"
        )));
    };

    let out_file = PathBuf::from(&output_path);
    let src_file = PathBuf::from(&source_path);
    let video_path = if !output_path.is_empty() && out_file.is_file() {
        output_path
    } else if !source_path.is_empty() && src_file.is_file() {
        source_path
    } else {
        output_path
    };

    let transcript_excerpt = extract_transcript_window(&words_json, start_s, end_s);
    let detected_focal_points = parse_crop_track_focals(&crop_path_json);
    let clip_dur = (end_s - start_s).max(0.5);
    let using_rendered_clip = Path::new(&video_path).is_file() && video_path == out_file.to_string_lossy();
    let duration_s = if using_rendered_clip {
        clip_dur
    } else if session_dur > 0.0 {
        session_dur
    } else {
        clip_dur
    };

    let (eff_w, eff_h) = if using_rendered_clip && format.to_ascii_lowercase().contains("916") && width > height {
        (1080, 1920)
    } else {
        (width.max(1) as u32, height.max(1) as u32)
    };

    Ok(ClipContext {
        clip_id,
        session_id,
        rank,
        hook_title,
        session_title,
        reason,
        social_caption,
        transcript_excerpt,
        start_s,
        end_s,
        peak_s,
        duration_s,
        source_width: eff_w,
        source_height: eff_h,
        format,
        video_path,
        existing_thumb_path: existing_thumb_path.filter(|p| !p.is_empty()),
        detected_focal_points,
    })
}

/// Lists available clips from AryoClip's SQLite database for the Thumbnail Studio clip selector.
pub fn list_available_clips(conn: &Connection, limit: usize) -> ThumbnailResult<Vec<ClipContext>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT c.id
        FROM clips c
        JOIN sessions s ON s.id = c.session_id
        ORDER BY CASE WHEN c.status = 'done' THEN 0 ELSE 1 END,
                 c.updated_at DESC,
                 c.score_total DESC
        LIMIT ?1
        "#,
    )?;
    let ids: Vec<String> = stmt
        .query_map(params![limit as i64], |r| r.get::<_, String>(0))?
        .filter_map(Result::ok)
        .collect();

    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(ctx) = load_clip_context(conn, &id) {
            out.push(ctx);
        }
    }
    Ok(out)
}

fn extract_transcript_window(words_json: &str, start_s: f64, end_s: f64) -> String {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(words_json) else {
        return String::new();
    };
    let Some(arr) = val.as_array() else {
        return String::new();
    };
    let mut tokens = Vec::new();
    for item in arr {
        let s = item.get("s").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let e = item.get("e").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if e >= start_s - 0.5 && s <= end_s + 0.5 {
            if let Some(t) = item.get("t").and_then(|v| v.as_str()) {
                let clean = t.trim();
                if !clean.is_empty() {
                    tokens.push(clean.to_string());
                }
            }
        }
        if tokens.len() >= 220 {
            break;
        }
    }
    tokens.join(" ")
}

fn parse_crop_track_focals(crop_json: &str) -> Vec<(f64, f32, f32, f32)> {
    if crop_json.trim().is_empty() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(crop_json) else {
        return Vec::new();
    };
    // `crop_tracks.path` can be an array of {t, cx, cy, w} or an object containing `points` / `shots`.
    let arr_opt = if let Some(a) = val.as_array() {
        Some(a)
    } else {
        val.get("points")
            .and_then(|v| v.as_array())
            .or_else(|| val.get("track").and_then(|v| v.as_array()))
    };
    let Some(arr) = arr_opt else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr.iter().take(120) {
        let t = item.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let cx = item.get("cx").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
        let cy = item.get("cy").and_then(|v| v.as_f64()).unwrap_or(0.4) as f32;
        let w = item.get("w").and_then(|v| v.as_f64()).unwrap_or(0.2) as f32;
        out.push((t, cx.clamp(0.1, 0.9), cy.clamp(0.1, 0.9), w.clamp(0.05, 0.9)));
    }
    out
}

/// Resolves bundled `ffmpeg` executable path from `engine_dir`, falling back to system PATH.
pub fn resolve_ffmpeg_bin(engine_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let bundled = engine_dir.join("bin").join(exe);
    if bundled.is_file() {
        return bundled;
    }
    PathBuf::from(exe)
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

/// Probes actual `(width, height)` of a video file using `ffprobe`.
pub fn probe_video_dimensions(video_path: &Path, engine_dir: &Path) -> Option<(u32, u32)> {
    if !video_path.is_file() {
        return None;
    }
    let ffprobe = resolve_ffprobe_bin(engine_dir);
    let mut cmd = Command::new(&ffprobe);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height",
        "-of",
        "csv=s=x:p=0",
    ])
    .arg(video_path);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?.trim();
    let (w_str, h_str) = line.split_once('x')?;
    let w = w_str.trim().parse::<u32>().ok()?;
    let h = h_str.trim().parse::<u32>().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

/// Extracts and scores up to `count` candidate frames from the clip video without modifying source media.
pub fn extract_candidate_frames(
    ctx: &ClipContext,
    engine_dir: &Path,
    out_dir: &Path,
    count: usize,
) -> ThumbnailResult<Vec<CandidateFrame>> {
    fs::create_dir_all(out_dir)?;
    let video_path = Path::new(&ctx.video_path);
    if !video_path.is_file() {
        // Fallback: if an existing thumbnail image exists, wrap it; otherwise generate a clean studio plate.
        if let Some(ref existing) = ctx.existing_thumb_path {
            let p = Path::new(existing);
            if p.is_file() {
                if let Ok(img) = image::open(p) {
                    let frame = score_image_frame(&img, p, 0, 0.0, &ctx.detected_focal_points, true);
                    return Ok(vec![frame]);
                }
            }
        }
        let fallback_path = out_dir.join("candidate_fallback.png");
        let pw = ctx.source_width.clamp(320, 1920);
        let ph = ctx.source_height.clamp(320, 1920);
        let img = generate_procedural_studio_plate(pw, ph);
        img.save(&fallback_path)?;
        let frame = score_image_frame(&img, &fallback_path, 0, 0.0, &[], true);
        return Ok(vec![frame]);
    }

    // Determine whether `video_path` is the already-trimmed clip (`0..clip_dur`) or full source (`start_s..end_s`).
    let clip_span = (ctx.end_s - ctx.start_s).max(0.8);
    let is_source_full = ctx.duration_s > clip_span + 1.5 && ctx.start_s > 0.2;
    let base_offset = if is_source_full { ctx.start_s } else { 0.0 };

    let n = count.clamp(3, 8);
    let mut timestamps = Vec::with_capacity(n + 1);

    if let Some(pk) = ctx.peak_s {
        let rel_pk = if is_source_full {
            pk.clamp(ctx.start_s, ctx.end_s)
        } else {
            (pk - ctx.start_s).clamp(0.1, (clip_span - 0.1).max(0.1))
        };
        timestamps.push(rel_pk);
    }

    let fractions = [0.15, 0.32, 0.50, 0.68, 0.85];
    for &f in fractions.iter().take(n) {
        let ts = base_offset + clip_span * f;
        if timestamps.iter().all(|&existing: &f64| (existing - ts).abs() > 0.25) {
            timestamps.push(ts);
        }
    }
    timestamps.truncate(n);

    let ffmpeg = resolve_ffmpeg_bin(engine_dir);
    let mut candidates = Vec::new();

    for (idx, &ts) in timestamps.iter().enumerate() {
        let frame_path = out_dir.join(format!("frame_cand_{idx:02}_{:.0}ms.jpg", ts * 1000.0));
        if !frame_path.is_file() {
            let mut cmd = Command::new(&ffmpeg);
            cmd.args([
                "-y",
                "-ss",
                &format!("{:.3}", ts.max(0.0)),
                "-i",
                &ctx.video_path,
                "-frames:v",
                "1",
                "-vf",
                "scale='min(1280,iw)':-2",
                "-q:v",
                "2",
            ])
            .arg(&frame_path);

            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);

            let _ = cmd.output();
        }

        if frame_path.is_file() {
            if let Ok(img) = image::open(&frame_path) {
                let rel_t = (ts - base_offset).max(0.0);
                let scored = score_image_frame(
                    &img,
                    &frame_path,
                    idx,
                    ts,
                    &ctx.detected_focal_points,
                    true,
                );
                let mut adjusted = scored;
                // Slightly boost frames near peak moment or detected face track
                if let Some((_ft, cx, cy, fw)) = nearest_focal(&ctx.detected_focal_points, rel_t) {
                    adjusted.face_present = fw >= 0.06;
                    adjusted.focal_x = cx;
                    adjusted.focal_y = cy;
                    if adjusted.face_present {
                        adjusted.total_score = (adjusted.total_score + 12.0).min(100.0);
                    }
                }
                candidates.push(adjusted);
            }
        }
    }

    if candidates.is_empty() {
        return Err(ThumbnailError::Media(
            "Gagal mengekstrak kandidat frame dari video menggunakan FFmpeg".into(),
        ));
    }

    candidates.sort_by(|a, b| {
        b.total_score
            .partial_cmp(&a.total_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (new_i, c) in candidates.iter_mut().enumerate() {
        c.index = new_i;
    }
    Ok(candidates)
}

/// Extracts a single frame at a user-requested timestamp.
pub fn extract_frame_at_timestamp(
    video_path: &Path,
    timestamp_s: f64,
    engine_dir: &Path,
    out_path: &Path,
) -> ThumbnailResult<CandidateFrame> {
    if !video_path.is_file() {
        return Err(ThumbnailError::NotFound(format!(
            "File video tidak ditemukan: {}",
            video_path.display()
        )));
    }
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let ffmpeg = resolve_ffmpeg_bin(engine_dir);
    let mut cmd = Command::new(&ffmpeg);
    cmd.args([
        "-y",
        "-ss",
        &format!("{:.3}", timestamp_s.max(0.0)),
        "-i",
    ])
    .arg(video_path)
    .args(["-frames:v", "1", "-q:v", "2"])
    .arg(out_path);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output()?;
    if !out.status.success() || !out_path.is_file() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(ThumbnailError::Media(format!(
            "FFmpeg frame extract gagal: {}",
            stderr.chars().rev().take(240).collect::<String>().chars().rev().collect::<String>()
        )));
    }
    let img = image::open(out_path)?;
    Ok(score_image_frame(&img, out_path, 0, timestamp_s, &[], true))
}

fn nearest_focal(focals: &[(f64, f32, f32, f32)], rel_t: f64) -> Option<(f64, f32, f32, f32)> {
    focals
        .iter()
        .copied()
        .min_by(|a, b| {
            (a.0 - rel_t)
                .abs()
                .partial_cmp(&(b.0 - rel_t).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

pub fn score_image_frame(
    img: &DynamicImage,
    path: &Path,
    index: usize,
    timestamp_s: f64,
    focals: &[(f64, f32, f32, f32)],
    include_data_url: bool,
) -> CandidateFrame {
    // Downsample to ~160x90 grayscale for fast Laplacian sharpness + brightness + contrast + saliency center
    let small = img.thumbnail(160, 90).to_rgba8();
    let (w, h) = small.dimensions();
    let total_px = (w * h).max(1) as f32;

    let mut luma = vec![0.0f32; (w * h) as usize];
    let mut sum = 0.0f32;
    let mut sum_sq = 0.0f32;

    for y in 0..h {
        for x in 0..w {
            let p = small.get_pixel(x, y);
            let y_val = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
            luma[(y * w + x) as usize] = y_val;
            sum += y_val;
            sum_sq += y_val * y_val;
        }
    }

    let mean = sum / total_px;
    let variance = (sum_sq / total_px - mean * mean).max(0.0);
    let std_dev = variance.sqrt();

    // Laplacian variance for sharpness + saliency center estimation
    let mut lap_sum = 0.0f32;
    let mut lap_sq = 0.0f32;
    let mut sal_wx = 0.0f32;
    let mut sal_wy = 0.0f32;
    let mut sal_w = 0.0f32;
    let mut count_lap = 0.0f32;

    if w > 2 && h > 2 {
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let c = luma[(y * w + x) as usize];
                let n = luma[((y - 1) * w + x) as usize];
                let s = luma[((y + 1) * w + x) as usize];
                let e = luma[(y * w + x + 1) as usize];
                let we = luma[(y * w + x - 1) as usize];
                let lap = (4.0 * c - n - s - e - we).abs();
                lap_sum += lap;
                lap_sq += lap * lap;
                count_lap += 1.0;

                // Weight detail away from extreme edges to find natural focal subject
                let nx = x as f32 / w as f32;
                let ny = y as f32 / h as f32;
                if (0.12..=0.88).contains(&nx) && (0.10..=0.85).contains(&ny) {
                    let wt = lap * (0.4 + c);
                    sal_wx += nx * wt;
                    sal_wy += ny * wt;
                    sal_w += wt;
                }
            }
        }
    }

    let lap_var = if count_lap > 0.0 {
        let lm = lap_sum / count_lap;
        (lap_sq / count_lap - lm * lm).max(0.0)
    } else {
        0.0
    };

    let sharpness_score = (lap_var * 950.0).clamp(10.0, 100.0);
    // Ideal mean brightness around 0.42..0.58 (penalize pure black frames or blown-out white frames)
    let brightness_score = (1.0 - ((mean - 0.48).abs() * 2.1)).clamp(0.05, 1.0) * 100.0;
    let contrast_score = (std_dev * 380.0).clamp(10.0, 100.0);

    let (focal_x, focal_y, face_present) = if let Some((_t, cx, cy, fw)) = focals.first().copied() {
        (cx, cy, fw >= 0.06)
    } else if sal_w > 0.001 {
        (
            (sal_wx / sal_w).clamp(0.25, 0.75),
            (sal_wy / sal_w).clamp(0.25, 0.65),
            false,
        )
    } else {
        (0.58, 0.42, false)
    };

    let total_score = (sharpness_score * 0.45 + brightness_score * 0.30 + contrast_score * 0.25)
        .clamp(1.0, 100.0);

    let image_data_url = if include_data_url {
        encode_preview_jpeg_data_url(img, 360)
    } else {
        None
    };

    CandidateFrame {
        index,
        timestamp_s,
        image_path: path.to_string_lossy().to_string(),
        image_data_url,
        sharpness_score,
        brightness_score,
        contrast_score,
        face_present,
        focal_x,
        focal_y,
        total_score,
    }
}

pub fn encode_preview_jpeg_data_url(img: &DynamicImage, max_w: u32) -> Option<String> {
    let (w, h) = img.dimensions();
    let scaled = if w > max_w {
        img.thumbnail(max_w, (max_w as f32 * (h as f32 / w.max(1) as f32)) as u32)
    } else {
        img.clone()
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 84);
    enc.encode_image(&scaled).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Some(format!("data:image/jpeg;base64,{b64}"))
}

pub fn generate_procedural_studio_plate(width: u32, height: u32) -> DynamicImage {
    let mut img = image::RgbaImage::new(width, height);
    for y in 0..height {
        let ny = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let nx = x as f32 / width.max(1) as f32;
            let glow = ((1.0 - ((nx - 0.68).powi(2) + (ny - 0.42).powi(2)).sqrt() * 1.6).max(0.0)).powi(2);
            let r = (14.0 + glow * 34.0 + nx * 12.0).clamp(0.0, 255.0) as u8;
            let g = (22.0 + glow * 115.0 + (1.0 - ny) * 16.0).clamp(0.0, 255.0) as u8;
            let b = (32.0 + glow * 108.0 + ny * 22.0).clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    DynamicImage::ImageRgba8(img)
}
