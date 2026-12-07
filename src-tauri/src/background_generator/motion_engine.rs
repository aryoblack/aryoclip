use std::path::Path;
use std::process::Command;

use crate::background_generator::models::{BgAspectRatio, EnhancementOptions, MotionEffect};
use crate::background_generator::{resolve_ffmpeg_bin, BgError, BgResult};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct MotionEngine;

impl MotionEngine {
    /// Converts a still image into an animated MP4 clip using FFmpeg zoompan & enhancement filters.
    pub fn animate_still_image(
        engine_dir: &Path,
        image_path: &Path,
        out_mp4: &Path,
        ratio: BgAspectRatio,
        resolution: &str,
        fps: u32,
        duration_s: f64,
        motion: MotionEffect,
        enh: &EnhancementOptions,
    ) -> BgResult<()> {
        if !image_path.is_file() {
            return Err(BgError::NotFound(format!(
                "Gambar sumber tidak ditemukan: {}",
                image_path.display()
            )));
        }
        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let (w, h) = ratio.dimensions(resolution);
        let fps = fps.clamp(24, 60);
        let dur = duration_s.clamp(3.0, 120.0);
        let total_frames = ((dur * fps as f64).round() as u32).max(24);

        // Build safe FFmpeg zoompan expression for each supported camera movement
        let zp = match motion {
            MotionEffect::SlowZoomOut => format!(
                "zoompan=z='max(1.18-0.18*(on/{total_frames}),1.0)':d={total_frames}:x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::PanLeft => format!(
                "zoompan=z='1.12':d={total_frames}:x='max(0,(iw-iw/zoom)*(1-on/{total_frames}))':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::PanRight => format!(
                "zoompan=z='1.12':d={total_frames}:x='min(iw-iw/zoom,(iw-iw/zoom)*(on/{total_frames}))':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::TiltUp => format!(
                "zoompan=z='1.12':d={total_frames}:x='iw/2-(iw/zoom/2)':y='max(0,(ih-ih/zoom)*(1-on/{total_frames}))':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::TiltDown => format!(
                "zoompan=z='1.12':d={total_frames}:x='iw/2-(iw/zoom/2)':y='min(ih-ih/zoom,(ih-ih/zoom)*(on/{total_frames}))':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::KenBurns | MotionEffect::CinematicPush => format!(
                "zoompan=z='min(1.0+0.14*(on/{total_frames}),1.16)':d={total_frames}:x='(iw-iw/zoom)*(0.35+0.30*(on/{total_frames}))':y='(ih-ih/zoom)*0.42':s={w}x{h}:fps={fps}"
            ),
            MotionEffect::SlowZoomIn => format!(
                "zoompan=z='min(1.0+0.15*(on/{total_frames}),1.18)':d={total_frames}:x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':s={w}x{h}:fps={fps}"
            ),
        };

        let mut filters = vec![
            format!(
                "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
                w * 2,
                h * 2,
                w * 2,
                h * 2
            ),
            zp,
            "setsar=1".to_string(),
        ];
        Self::push_enhancement_filters(&mut filters, enh);

        let ffmpeg = resolve_ffmpeg_bin(engine_dir);
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(image_path)
            .args(["-vf", &filters.join(","), "-t", &format!("{dur:.2}")])
            .args([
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
                "Motion engine FFmpeg gagal: {}",
                err.chars().rev().take(240).collect::<String>().chars().rev().collect::<String>()
            )));
        }
        Ok(())
    }

    /// Applies color grading, blur, vignette, film grain, slow-motion, and dark overlay to an existing video.
    pub fn enhance_video(
        engine_dir: &Path,
        src_video: &Path,
        out_mp4: &Path,
        ratio: BgAspectRatio,
        resolution: &str,
        fps: u32,
        target_duration_s: f64,
        enh: &EnhancementOptions,
    ) -> BgResult<()> {
        if !src_video.is_file() {
            return Err(BgError::NotFound(format!(
                "Video sumber tidak ditemukan: {}",
                src_video.display()
            )));
        }
        if let Some(parent) = out_mp4.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let (w, h) = ratio.dimensions(resolution);
        let fps = fps.clamp(24, 60);
        let dur = target_duration_s.clamp(3.0, 180.0);

        let mut filters = vec![format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps={fps}"
        )];
        if enh.slow_motion {
            filters.push("setpts=1.35*PTS".to_string());
        }
        Self::push_enhancement_filters(&mut filters, enh);

        let ffmpeg = resolve_ffmpeg_bin(engine_dir);
        let mut cmd = Command::new(&ffmpeg);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-stream_loop",
            "-1",
            "-i",
        ])
        .arg(src_video)
        .args(["-t", &format!("{dur:.2}"), "-vf", &filters.join(",")])
        .args([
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
                "Video enhancement gagal: {}",
                err.chars().rev().take(240).collect::<String>().chars().rev().collect::<String>()
            )));
        }
        Ok(())
    }

    pub fn push_enhancement_filters(filters: &mut Vec<String>, enh: &EnhancementOptions) {
        let br = enh.brightness.clamp(-0.35, 0.35);
        let ct = enh.contrast.clamp(0.7, 1.6);
        let sat = enh.saturation.clamp(0.2, 2.0);
        if br.abs() > 0.01 || (ct - 1.0).abs() > 0.01 || (sat - 1.0).abs() > 0.01 {
            filters.push(format!("eq=brightness={br:.2}:contrast={ct:.2}:saturation={sat:.2}"));
        }
        if enh.blur > 0 {
            let b = enh.blur.min(20);
            filters.push(format!("boxblur={b}:1"));
        }
        if enh.vignette {
            filters.push("vignette=PI/4".to_string());
        }
        if enh.film_grain {
            filters.push("noise=alls=7:allf=t".to_string());
        }
        let dark = enh.dark_overlay.clamp(0.0, 0.85);
        if dark > 0.01 {
            filters.push(format!(
                "drawbox=x=0:y=0:w=iw:h=ih:color=black@{dark:.2}:t=fill"
            ));
        }
    }
}
