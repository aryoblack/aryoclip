//! FFmpeg Video Render Engine (`QuoteRenderService`) for AryoClip Quote Video Generator.
//!
//! - Uses bundled FFmpeg (`engine/bin/ffmpeg.exe`) asynchronously via `tokio::process::Command`.
//! - Supports 9:16 (1080x1920), 16:9 (1920x1080), 1:1 (1080x1080), configurable FPS, H.264 + AAC MP4.
//! - Applies automatic aspect-ratio center cropping, optional blur, darkening overlay,
//!   subtle Ken Burns motion for static images, ASS animated subtitles with bundled fonts,
//!   and multi-track audio mixing with automatic ducking & normalization.
//! - Streams `-progress pipe:1` for real-time percentage callbacks and supports immediate cancellation.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::quote::models::VideoRatio;
use crate::quote::music_service::MusicService;
use crate::quote::{resolve_ffmpeg_bin, QuoteError, QuoteResult};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct RenderSpec {
    pub background_path: PathBuf,
    pub is_video_background: bool,
    pub subtitle_ass_path: PathBuf,
    pub voice_path: Option<PathBuf>,
    pub music_path: Option<PathBuf>,
    pub output_path: PathBuf,
    pub ratio: VideoRatio,
    pub duration_s: f64,
    pub fps: u32,
    pub blur: u32,
    pub overlay_darkness: f32,
    pub music_volume: f32,
    pub music_ducking: bool,
}

pub struct QuoteRenderService;

impl QuoteRenderService {
    /// Escapes a Windows/POSIX file path for FFmpeg's `ass=` / `fontsdir=` filter syntax.
    pub fn escape_ffmpeg_filter_path(path: &Path) -> String {
        let s = path.to_string_lossy().replace('\\', "/");
        s.replace(':', "\\:").replace('\'', "\\'")
    }

    /// Renders the final H.264 + AAC MP4 asynchronously with live progress and cancellation support.
    pub async fn render_mp4<F>(
        engine_dir: &Path,
        spec: &RenderSpec,
        cancel_flag: Arc<AtomicBool>,
        mut on_progress: F,
    ) -> QuoteResult<PathBuf>
    where
        F: FnMut(f32) + Send,
    {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(QuoteError::Cancelled);
        }
        if !spec.background_path.is_file() {
            return Err(QuoteError::Render(format!(
                "File visual background tidak ditemukan: {}",
                spec.background_path.display()
            )));
        }
        if !spec.subtitle_ass_path.is_file() {
            return Err(QuoteError::Render("File subtitle ASS tidak ditemukan".into()));
        }
        if let Some(parent) = spec.output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let (w, h) = spec.ratio.dimensions();
        let fps = spec.fps.clamp(24, 60);
        let dur = spec.duration_s.max(3.0);
        let ffmpeg = resolve_ffmpeg_bin(engine_dir);

        let mut cmd = Command::new(&ffmpeg);
        cmd.arg("-y")
            .args(["-hide_banner", "-loglevel", "error", "-progress", "pipe:1"]);

        // Input 0: Visual background (looped image or looped video)
        if spec.is_video_background {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(&spec.background_path);
        } else {
            cmd.args(["-loop", "1", "-framerate", &fps.to_string(), "-i"])
                .arg(&spec.background_path);
        }

        let mut next_idx = 1usize;
        let voice_idx = if let Some(ref vp) = spec.voice_path {
            if vp.is_file() {
                cmd.arg("-i").arg(vp);
                let idx = next_idx;
                next_idx += 1;
                Some(idx)
            } else {
                None
            }
        } else {
            None
        };

        let music_idx = if let Some(ref mp) = spec.music_path {
            if mp.is_file() {
                cmd.arg("-i").arg(mp);
                let idx = next_idx;
                Some(idx)
            } else {
                None
            }
        } else {
            None
        };

        // Video filter chain: aspect crop/scale -> subtle Ken Burns motion for static images -> optional blur -> darken overlay -> ASS burn-in
        let mut v_filters: Vec<String> = vec![format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps={fps}"
        )];

        if !spec.is_video_background {
            v_filters.push(format!(
                "zoompan=z='min(zoom+0.0007,1.14)':d=1:x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps}"
            ));
        }

        if spec.blur > 0 {
            let b = spec.blur.min(20);
            v_filters.push(format!("boxblur={b}:1"));
        }

        let darkness = spec.overlay_darkness.clamp(0.0, 0.85);
        if darkness > 0.01 {
            v_filters.push(format!("drawbox=x=0:y=0:w=iw:h=ih:color=black@{darkness:.2}:t=fill"));
        }

        let ass_escaped = Self::escape_ffmpeg_filter_path(&spec.subtitle_ass_path);
        let fonts_dir = engine_dir.join("fonts");
        if fonts_dir.is_dir() {
            let fonts_escaped = Self::escape_ffmpeg_filter_path(&fonts_dir);
            v_filters.push(format!("ass='{ass_escaped}':fontsdir='{fonts_escaped}'"));
        } else {
            v_filters.push(format!("ass='{ass_escaped}'"));
        }

        let mut filter_complex = format!("[0:v]{}[vout]", v_filters.join(","));
        let audio_filter = MusicService::build_audio_mix_filter(
            voice_idx.is_some(),
            music_idx.is_some(),
            voice_idx.unwrap_or(1),
            music_idx.unwrap_or(1),
            dur,
            spec.music_volume,
            spec.music_ducking,
        );
        if let Some(ref af) = audio_filter {
            filter_complex.push(';');
            filter_complex.push_str(af);
        }

        cmd.args(["-filter_complex", &filter_complex])
            .args(["-map", "[vout]"]);

        if audio_filter.is_some() {
            cmd.args(["-map", "[aout]", "-c:a", "aac", "-b:a", "192k"]);
        } else {
            cmd.arg("-an");
        }

        cmd.args([
            "-t",
            &format!("{dur:.2}"),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&spec.output_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| QuoteError::Render(format!("Gagal menjalankan FFmpeg: {e}")))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let stderr_task = tokio::spawn(async move {
            let mut err_buf = String::new();
            if let Some(err) = stderr {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if err_buf.len() < 4000 {
                        err_buf.push_str(&line);
                        err_buf.push('\n');
                    }
                }
            }
            err_buf
        });

        if let Some(out) = stdout {
            let mut reader = BufReader::new(out).lines();
            let total_us = (dur * 1_000_000.0).max(1.0);
            while let Ok(Some(line)) = reader.next_line().await {
                if cancel_flag.load(Ordering::Relaxed) {
                    let _ = child.kill().await;
                    return Err(QuoteError::Cancelled);
                }
                if let Some(val) = line.strip_prefix("out_time_us=") {
                    if let Ok(us) = val.trim().parse::<f64>() {
                        let pct = ((us / total_us) * 100.0).clamp(0.0, 99.0) as f32;
                        on_progress(pct);
                    }
                }
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|e| QuoteError::Render(format!("FFmpeg wait error: {e}")))?;
        let stderr_text = stderr_task.await.unwrap_or_default();

        if cancel_flag.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&spec.output_path);
            return Err(QuoteError::Cancelled);
        }

        if !status.success() || !spec.output_path.is_file() {
            return Err(QuoteError::Render(format!(
                "FFmpeg render gagal (exit {:?}): {}",
                status.code(),
                stderr_text.trim()
            )));
        }

        on_progress(100.0);
        Ok(spec.output_path.clone())
    }
}
