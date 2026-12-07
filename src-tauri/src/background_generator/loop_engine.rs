use std::path::Path;
use std::process::Command;

use crate::background_generator::{resolve_ffmpeg_bin, resolve_ffprobe_bin, BgError, BgResult};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct LoopEngine;

impl LoopEngine {
    pub fn probe_duration_and_dims(engine_dir: &Path, video_path: &Path) -> (f64, u32, u32) {
        if !video_path.is_file() {
            return (0.0, 0, 0);
        }
        let ffprobe = resolve_ffprobe_bin(engine_dir);
        let mut cmd = Command::new(&ffprobe);
        cmd.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,duration",
            "-of",
            "csv=s=,:p=0",
        ])
        .arg(video_path);

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(line) = s.lines().next() {
                    let parts: Vec<&str> = line.trim().split(',').collect();
                    let w = parts.first().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                    let h = parts.get(1).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                    let d = parts.get(2).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
                    return (d, w, h);
                }
            }
        }
        (0.0, 0, 0)
    }

    /// Concatenates multiple scene videos with smooth crossfades (`xfade`) and/or creates a seamless loop
    /// matching `target_duration_s`.
    pub fn concat_and_loop(
        engine_dir: &Path,
        scene_videos: &[&Path],
        out_mp4: &Path,
        target_duration_s: f64,
        auto_loop: bool,
    ) -> BgResult<()> {
        if scene_videos.is_empty() {
            return Err(BgError::Validation("Tidak ada scene video untuk digabungkan".into()));
        }
        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let ffmpeg = resolve_ffmpeg_bin(engine_dir);
        let target_dur = target_duration_s.clamp(3.0, 180.0);

        if scene_videos.len() == 1 {
            let src = scene_videos[0];
            let (src_dur, _, _) = Self::probe_duration_and_dims(engine_dir, src);
            if !auto_loop || src_dur <= 0.1 || (src_dur - target_dur).abs() < 0.4 {
                let mut cmd = Command::new(&ffmpeg);
                cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-stream_loop", "-1", "-i"])
                    .arg(src)
                    .args(["-t", &format!("{target_dur:.2}"), "-c:v", "libx264", "-preset", "veryfast", "-crf", "19", "-pix_fmt", "yuv420p", "-an"])
                    .arg(out_mp4);
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);
                let out = cmd.output()?;
                if !out.status.success() || !out_mp4.is_file() {
                    return Err(BgError::Media("Gagal memproses loop background video".into()));
                }
                return Ok(());
            }

            // Self-crossfade loop repeated enough times to cover target_dur cleanly
            let fade = 0.6f64.min(src_dur * 0.2);
            let step = (src_dur - fade).max(0.5);
            let repeats = (((target_dur - fade).max(step)) / step).ceil() as usize;
            let repeats = repeats.clamp(2, 16);
            let mut cmd = Command::new(&ffmpeg);
            cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
            for _ in 0..repeats {
                cmd.arg("-i").arg(src);
            }
            let mut fc_parts = Vec::new();
            let mut prev = "[0:v]".to_string();
            for i in 1..repeats {
                let off = step * (i as f64);
                let out_lbl = if i == repeats - 1 { "[v]".to_string() } else { format!("[vx{i}]") };
                fc_parts.push(format!("{prev}[{i}:v]xfade=transition=fade:duration={fade:.2}:offset={off:.2}{out_lbl}"));
                prev = out_lbl;
            }
            let fc = fc_parts.join(";");
            cmd.args([
                    "-filter_complex",
                    &fc,
                    "-map",
                    "[v]",
                    "-t",
                    &format!("{target_dur:.2}"),
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "19",
                    "-pix_fmt",
                    "yuv420p",
                    "-an",
                ])
                .arg(out_mp4);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd.output()?;
            if out.status.success() && out_mp4.is_file() {
                return Ok(());
            }
        }

        // Multi-scene concatenation via xfade chain
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
        for p in scene_videos {
            cmd.arg("-i").arg(p);
        }

        let mut fc_parts = Vec::new();
        let mut cur_label = "[0:v]".to_string();
        let mut acc_dur = Self::probe_duration_and_dims(engine_dir, scene_videos[0]).0.max(3.0);
        for (i, p) in scene_videos.iter().enumerate().skip(1) {
            let next_dur = Self::probe_duration_and_dims(engine_dir, p).0.max(3.0);
            let fade = 0.5f64.min(acc_dur * 0.25).min(next_dur * 0.25);
            let offset = (acc_dur - fade).max(0.2);
            let out_lbl = if i == scene_videos.len() - 1 {
                "[v]".to_string()
            } else {
                format!("[v{i}]")
            };
            fc_parts.push(format!(
                "{cur_label}[{i}:v]xfade=transition=fade:duration={fade:.2}:offset={offset:.2}{out_lbl}"
            ));
            cur_label = out_lbl;
            acc_dur = offset + next_dur;
        }

        cmd.args([
            "-filter_complex",
            &fc_parts.join(";"),
            "-map",
            "[v]",
            "-t",
            &format!("{target_dur:.2}"),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "19",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ])
        .arg(out_mp4);

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd.output()?;
        if !out.status.success() || !out_mp4.is_file() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(BgError::Media(format!(
                "Gagal menggabungkan scene background: {}",
                err.chars().rev().take(240).collect::<String>().chars().rev().collect::<String>()
            )));
        }
        Ok(())
    }
}
