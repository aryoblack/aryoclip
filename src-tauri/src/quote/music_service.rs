//! Background Music Engine (`MusicService`) for AryoClip Quote Video Generator.
//!
//! - Local music import with path/extension/size validation & license metadata.
//! - Category-based music library (`Emotional`, `Cinematic`, `Piano`, `Ambient`, `Inspirational`).
//! - Royalty-free procedural harmonic background bed synthesis via FFmpeg when no local music
//!   is attached (so every quote video can have clean ambient music out-of-the-box).
//! - Builds FFmpeg filter graphs for volume control, fade-in, fade-out, automatic voice ducking
//!   (`sidechaincompress`), and loudness normalization (`loudnorm`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{params, Connection};
use serde_json::json;
use uuid::Uuid;

use crate::quote::models::QuoteAsset;
use crate::quote::voice_service::probe_audio_duration;
use crate::quote::{
    resolve_ffmpeg_bin, sanitize_filename, utc_now_iso, validate_media_file, QuoteError,
    QuoteResult, ALLOWED_AUDIO_EXTS,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct MusicService;

impl MusicService {
    /// Imports a local audio track into AryoClip's quote music library.
    pub fn import_local_music(
        conn: &Connection,
        data_dir: &Path,
        engine_dir: &Path,
        raw_path: &str,
        category: &str,
        license_info: Option<&str>,
    ) -> QuoteResult<QuoteAsset> {
        let src = validate_media_file(raw_path, ALLOWED_AUDIO_EXTS)?;
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp3")
            .to_ascii_lowercase();
        let orig_name = src.file_stem().and_then(|s| s.to_str()).unwrap_or("music");

        let music_dir = data_dir.join("quote_assets").join("music");
        fs::create_dir_all(&music_dir)?;

        let id = format!("qa_mus_{}", Uuid::new_v4().simple());
        let dest = music_dir.join(format!("{}_{}.{}", id, sanitize_filename(orig_name), ext));
        fs::copy(&src, &dest)?;

        let dur = probe_audio_duration(engine_dir, &dest).unwrap_or(0.0);
        let now = utc_now_iso();
        let license = license_info
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("User licensed / royalty-free local music");
        let meta = json!({ "ext": ext, "category": category });

        conn.execute(
            "INSERT INTO quote_assets
             (id, project_id, name, asset_type, source_type, provider, file_path, source_url,
              license_info, category, duration_s, metadata_json, created_at, updated_at)
             VALUES (?1,NULL,?2,'audio','local','local',?3,'',?4,?5,?6,?7,?8,?8)",
            params![
                id,
                orig_name,
                dest.to_string_lossy().to_string(),
                license,
                category,
                dur,
                meta.to_string(),
                now,
            ],
        )?;

        crate::quote::visual_service::VisualAssetService::get_asset(conn, &id)
    }

    /// Resolves background music for a render job: selected local track, category match, or procedural bed.
    pub fn resolve_music_track(
        conn: &Connection,
        engine_dir: &Path,
        work_dir: &Path,
        music_style: &str,
        music_asset_id: Option<&str>,
        duration_s: f64,
    ) -> QuoteResult<Option<PathBuf>> {
        if music_style.eq_ignore_ascii_case("no music") || music_style.eq_ignore_ascii_case("none") {
            return Ok(None);
        }

        if let Some(aid) = music_asset_id.filter(|s| !s.trim().is_empty()) {
            if let Ok(asset) = crate::quote::visual_service::VisualAssetService::get_asset(conn, aid) {
                let p = PathBuf::from(&asset.file_path);
                if p.is_file() {
                    return Ok(Some(p));
                }
            }
        }

        // Try matching a local music asset in the same category
        if let Ok(assets) = crate::quote::visual_service::VisualAssetService::list_assets(conn, Some("audio")) {
            if let Some(found) = assets.into_iter().find(|a| {
                a.category.eq_ignore_ascii_case(music_style) && Path::new(&a.file_path).is_file()
            }) {
                return Ok(Some(PathBuf::from(found.file_path)));
            }
        }

        // Synthesize a clean, soft, royalty-free procedural chord pad matching the requested mood
        let out_wav = work_dir.join(format!("bgm_{}.wav", Uuid::new_v4().simple()));
        Self::synthesize_ambient_bed(engine_dir, &out_wav, music_style, duration_s)?;
        Ok(Some(out_wav))
    }

    /// Synthesizes a warm, non-intrusive harmonic ambient pad via FFmpeg `aevalsrc` (100% original/CC0).
    pub fn synthesize_ambient_bed(
        engine_dir: &Path,
        out_wav: &Path,
        music_style: &str,
        duration_s: f64,
    ) -> QuoteResult<()> {
        if let Some(parent) = out_wav.parent() {
            fs::create_dir_all(parent)?;
        }
        let dur = duration_s.max(3.0);
        let (f1, f2, f3) = match music_style.to_ascii_lowercase().as_str() {
            s if s.contains("cinematic") => (130.81, 196.00, 261.63), // C3-G3-C4 warm cinematic fifth
            s if s.contains("piano") => (220.00, 261.63, 329.63),     // A minor triad
            s if s.contains("inspirational") => (174.61, 220.00, 261.63), // F major
            s if s.contains("ambient") => (146.83, 220.00, 293.66),   // D sus
            _ => (164.81, 196.00, 246.94),                            // E minor emotional pad
        };
        let expr = format!(
            "0.10*sin(2*PI*{f1}*t)*(0.7+0.3*sin(0.25*PI*t))+0.07*sin(2*PI*{f2}*t)+0.05*sin(2*PI*{f3}*t)"
        );
        let ffmpeg = resolve_ffmpeg_bin(engine_dir);
        let mut cmd = Command::new(&ffmpeg);
        cmd.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("aevalsrc={expr}:s=48000:d={dur:.2}"),
            "-af",
            "lowpass=f=900,aresample=48000",
            "-ac",
            "2",
        ])
        .arg(out_wav);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let status = cmd.status();
        if status.map(|s| s.success()).unwrap_or(false) && out_wav.is_file() {
            return Ok(());
        }
        Err(QuoteError::Media("Gagal membuat audio latar prosedural dengan FFmpeg".into()))
    }

    /// Builds FFmpeg filter_complex audio mixing string with fade-in, fade-out, ducking, and loudnorm.
    pub fn build_audio_mix_filter(
        has_voice: bool,
        has_music: bool,
        voice_input_idx: usize,
        music_input_idx: usize,
        duration_s: f64,
        music_volume: f32,
        ducking: bool,
    ) -> Option<String> {
        let vol = music_volume.clamp(0.02, 0.9);
        let fade_out_start = (duration_s - 1.5).max(0.5);

        match (has_voice, has_music) {
            (true, true) => {
                if ducking {
                    Some(format!(
                        "[{voice_input_idx}:a]aresample=48000,loudnorm=I=-16:TP=-1.5:LRA=11,asplit=2[vo_mix][vo_sc];\
                         [{music_input_idx}:a]aloop=loop=-1:size=2e+09,atrim=0:{duration_s:.2},asetpts=PTS-STARTPTS,\
                         volume={vol:.3},afade=t=in:st=0:d=1.2,afade=t=out:st={fade_out_start:.2}:d=1.5[bgm_raw];\
                         [bgm_raw][vo_sc]sidechaincompress=threshold=0.04:ratio=6:attack=25:release=350[bgm_duck];\
                         [vo_mix][bgm_duck]amix=inputs=2:duration=first:dropout_transition=2,loudnorm=I=-15:TP=-1.5:LRA=11[aout]"
                    ))
                } else {
                    Some(format!(
                        "[{voice_input_idx}:a]aresample=48000,loudnorm=I=-16:TP=-1.5:LRA=11[vo_mix];\
                         [{music_input_idx}:a]aloop=loop=-1:size=2e+09,atrim=0:{duration_s:.2},asetpts=PTS-STARTPTS,\
                         volume={vol:.3},afade=t=in:st=0:d=1.2,afade=t=out:st={fade_out_start:.2}:d=1.5[bgm_mix];\
                         [vo_mix][bgm_mix]amix=inputs=2:duration=first:dropout_transition=2,loudnorm=I=-15:TP=-1.5:LRA=11[aout]"
                    ))
                }
            }
            (true, false) => Some(format!(
                "[{voice_input_idx}:a]aresample=48000,loudnorm=I=-16:TP=-1.5:LRA=11[aout]"
            )),
            (false, true) => Some(format!(
                "[{music_input_idx}:a]aloop=loop=-1:size=2e+09,atrim=0:{duration_s:.2},asetpts=PTS-STARTPTS,\
                 volume={vol:.3},afade=t=in:st=0:d=1.2,afade=t=out:st={fade_out_start:.2}:d=1.5,\
                 loudnorm=I=-16:TP=-1.5:LRA=11[aout]"
            )),
            (false, false) => None,
        }
    }
}
