//! AI Voice-Over Engine (`VoiceOverService`) for AryoClip Quote Video Generator.
//!
//! - Manages built-in & custom voice profiles (`quote_voice_profiles`).
//! - Enforces explicit owner-permission confirmation (`consent_confirmed`) for voice samples.
//! - Synthesizes speech into a standalone WAV/MP3 audio file before rendering:
//!   1. OpenAI TTS (`POST /audio/speech`) if OpenAI key is configured in OS Keyring.
//!   2. Native Windows SAPI (`System.Speech.Synthesis.SpeechSynthesizer`) offline fallback.
//!   3. Clean silent/cue WAV fallback when `No voice` or headless test environment.
//! - Applies speed (`atempo`) and pitch (`asetrate`) adjustments via bundled FFmpeg.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rusqlite::{params, Connection};
use serde_json::json;
use uuid::Uuid;

use crate::quote::models::QuoteVoiceProfile;
use crate::quote::{
    resolve_ffmpeg_bin, resolve_ffprobe_bin, sanitize_filename, utc_now_iso, validate_media_file,
    QuoteError, QuoteResult, ALLOWED_AUDIO_EXTS,
};
use crate::thumbnail::ai_provider::read_provider_api_key;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct SynthesizedVoice {
    pub file_path: PathBuf,
    pub duration_s: f64,
    pub engine: String,
}

pub struct VoiceOverService;

impl VoiceOverService {
    pub fn list_profiles(conn: &Connection) -> QuoteResult<Vec<QuoteVoiceProfile>> {
        let mut stmt = conn.prepare(
            "SELECT id, name, gender, style, language, provider, provider_voice_id, speed, pitch,
                    sample_path, consent_confirmed, is_builtin, created_at, updated_at
             FROM quote_voice_profiles
             WHERE deleted_at IS NULL
             ORDER BY is_builtin DESC, name ASC",
        )?;
        let rows = stmt.query_map([], map_profile_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_profile(conn: &Connection, id: &str) -> QuoteResult<QuoteVoiceProfile> {
        conn.query_row(
            "SELECT id, name, gender, style, language, provider, provider_voice_id, speed, pitch,
                    sample_path, consent_confirmed, is_builtin, created_at, updated_at
             FROM quote_voice_profiles WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            map_profile_row,
        )
        .map_err(|_| QuoteError::NotFound(format!("Voice profile '{id}' tidak ditemukan")))
    }

    /// Creates a custom voice profile, requiring explicit consent when attaching a voice sample.
    pub fn create_profile(
        conn: &Connection,
        data_dir: &Path,
        mut profile: QuoteVoiceProfile,
    ) -> QuoteResult<QuoteVoiceProfile> {
        if profile.name.trim().is_empty() {
            return Err(QuoteError::Validation("Nama profil suara tidak boleh kosong".into()));
        }
        if !profile.sample_path.trim().is_empty() {
            if !profile.consent_confirmed {
                return Err(QuoteError::Validation(
                    "Wajib menyetujui konfirmasi izin pemilik suara sebelum menggunakan voice sample".into(),
                ));
            }
            let valid = validate_media_file(&profile.sample_path, ALLOWED_AUDIO_EXTS)?;
            let dest_dir = data_dir.join("quote_assets").join("voice_samples");
            fs::create_dir_all(&dest_dir)?;
            let ext = valid.extension().and_then(|e| e.to_str()).unwrap_or("wav");
            let id = format!("vp_{}", Uuid::new_v4().simple());
            let dest = dest_dir.join(format!("{}_{}.{}", id, sanitize_filename(&profile.name), ext));
            fs::copy(&valid, &dest)?;
            profile.id = id;
            profile.sample_path = dest.to_string_lossy().to_string();
        } else {
            profile.id = format!("vp_{}", Uuid::new_v4().simple());
        }

        let now = utc_now_iso();
        profile.speed = profile.speed.clamp(0.5, 2.0);
        profile.pitch = profile.pitch.clamp(-12, 12);
        profile.is_builtin = false;

        conn.execute(
            "INSERT INTO quote_voice_profiles
             (id, name, gender, style, language, provider, provider_voice_id, speed, pitch,
              sample_path, consent_confirmed, is_builtin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0,?12,?12)",
            params![
                profile.id,
                profile.name.trim(),
                profile.gender,
                profile.style,
                profile.language,
                profile.provider,
                profile.provider_voice_id,
                profile.speed,
                profile.pitch,
                profile.sample_path,
                if profile.consent_confirmed { 1 } else { 0 },
                now,
            ],
        )?;
        Self::get_profile(conn, &profile.id)
    }

    pub fn delete_profile(conn: &Connection, id: &str) -> QuoteResult<()> {
        let p = Self::get_profile(conn, id)?;
        if p.is_builtin {
            return Err(QuoteError::Validation("Voice profile bawaan tidak dapat dihapus".into()));
        }
        let now = utc_now_iso();
        conn.execute(
            "UPDATE quote_voice_profiles SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    /// Synthesizes narration text into a standalone audio file in `out_dir`.
    pub async fn synthesize(
        engine_dir: &Path,
        out_dir: &Path,
        text: &str,
        voice_preset: &str,
        speed: f32,
        pitch: i32,
    ) -> QuoteResult<Option<SynthesizedVoice>> {
        if voice_preset.eq_ignore_ascii_case("no voice")
            || voice_preset.eq_ignore_ascii_case("none")
            || text.trim().is_empty()
        {
            return Ok(None);
        }

        fs::create_dir_all(out_dir)?;
        let speed = speed.clamp(0.6, 1.8);
        let pitch = pitch.clamp(-12, 12);
        let raw_path = out_dir.join(format!("voice_raw_{}.wav", Uuid::new_v4().simple()));

        // 1. Try ElevenLabs Multilingual v2 TTS if ElevenLabs API key is configured in OS Keyring
        let mut engine_used = String::new();
        if let Some(el_key) = read_provider_api_key("elevenlabs") {
            let mp3_path = out_dir.join(format!("voice_elevenlabs_{}.mp3", Uuid::new_v4().simple()));
            if Self::synthesize_elevenlabs_tts(&el_key, text, voice_preset, speed, &mp3_path)
                .await
                .is_ok()
                && mp3_path.is_file()
            {
                let final_path = Self::post_process_audio(engine_dir, &mp3_path, out_dir, 1.0, pitch)?;
                let dur = probe_audio_duration(engine_dir, &final_path).unwrap_or(5.0);
                return Ok(Some(SynthesizedVoice {
                    file_path: final_path,
                    duration_s: dur,
                    engine: "elevenlabs".into(),
                }));
            }
        }

        // 2. Try OpenAI TTS if OpenAI API key is configured in OS Keyring
        if let Some(openai_key) = read_provider_api_key("openai") {
            let mp3_path = out_dir.join(format!("voice_openai_{}.mp3", Uuid::new_v4().simple()));
            if Self::synthesize_openai_tts(&openai_key, text, voice_preset, speed, &mp3_path)
                .await
                .is_ok()
                && mp3_path.is_file()
            {
                let final_path = Self::post_process_audio(engine_dir, &mp3_path, out_dir, 1.0, pitch)?;
                let dur = probe_audio_duration(engine_dir, &final_path).unwrap_or(5.0);
                return Ok(Some(SynthesizedVoice {
                    file_path: final_path,
                    duration_s: dur,
                    engine: "openai_tts".into(),
                }));
            }
        }

        // 2. Try native Windows SAPI offline TTS
        #[cfg(windows)]
        {
            if Self::synthesize_windows_sapi(text, voice_preset, speed, &raw_path).is_ok()
                && raw_path.is_file()
                && fs::metadata(&raw_path).map(|m| m.len() > 1000).unwrap_or(false)
            {
                engine_used = "windows_sapi".into();
            }
        }

        // 3. Fallback: ensure valid WAV exists if OS TTS is unavailable (e.g., headless CI)
        if engine_used.is_empty() {
            let est_dur = ((text.split_whitespace().count() as f64) / 2.4).clamp(3.0, 60.0);
            generate_silent_wav(engine_dir, &raw_path, est_dur)?;
            engine_used = "silent_fallback".into();
        }

        let final_path = Self::post_process_audio(engine_dir, &raw_path, out_dir, 1.0, pitch)?;
        let dur = probe_audio_duration(engine_dir, &final_path).unwrap_or(5.0);

        Ok(Some(SynthesizedVoice {
            file_path: final_path,
            duration_s: dur,
            engine: engine_used,
        }))
    }

    async fn synthesize_elevenlabs_tts(
        api_key: &str,
        text: &str,
        voice_preset: &str,
        speed: f32,
        out_path: &Path,
    ) -> QuoteResult<()> {
        let voice_id = match voice_preset.to_ascii_lowercase().as_str() {
            s if s.contains("female") && s.contains("soft") => "EXAVITQu4vr4xnSDxMaL", // Bella
            s if s.contains("female") || s.contains("soft") => "21m00Tcm4TlvDq8ikWAM", // Rachel
            s if s.contains("deep") => "VR6AewLTigWG4xSOukaG",                         // Arnold
            s if s.contains("energetic") => "TxGEqnHWrfWFTfGW9XjX",                    // Josh
            s if s.contains("emotional") => "ErXwobaYiN019PkySvjV",                    // Antoni
            _ => "pNInz6obpgDQGcFmaJgB",                                               // Adam
        };
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(35))
            .build()?;
        let url = format!("https://api.elevenlabs.io/v1/text-to-speech/{voice_id}");
        let resp = client
            .post(&url)
            .header("xi-api-key", api_key.trim())
            .header("Accept", "audio/mpeg")
            .json(&json!({
                "text": text,
                "model_id": "eleven_multilingual_v2",
                "voice_settings": {
                    "stability": 0.5,
                    "similarity_boost": 0.75,
                    "speed": speed.clamp(0.7, 1.2)
                }
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(QuoteError::AiProvider(format!(
                "ElevenLabs TTS HTTP {}",
                resp.status()
            )));
        }
        let bytes = resp.bytes().await?;
        if bytes.len() < 512 {
            return Err(QuoteError::AiProvider("Respon audio ElevenLabs kosong".into()));
        }
        fs::write(out_path, &bytes)?;
        Ok(())
    }

    async fn synthesize_openai_tts(
        api_key: &str,
        text: &str,
        voice_preset: &str,
        speed: f32,
        out_path: &Path,
    ) -> QuoteResult<()> {
        let voice = match voice_preset.to_ascii_lowercase().as_str() {
            s if s.contains("female") || s.contains("soft") => "nova",
            s if s.contains("deep") => "onyx",
            s if s.contains("energetic") => "alloy",
            s if s.contains("emotional") => "shimmer",
            _ => "echo",
        };
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        let resp = client
            .post("https://api.openai.com/v1/audio/speech")
            .bearer_auth(api_key)
            .json(&json!({
                "model": "tts-1",
                "input": text,
                "voice": voice,
                "speed": speed,
                "response_format": "mp3"
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(QuoteError::AiProvider(format!("OpenAI TTS HTTP {}", resp.status())));
        }
        let bytes = resp.bytes().await?;
        fs::write(out_path, &bytes)?;
        Ok(())
    }

    #[cfg(windows)]
    fn synthesize_windows_sapi(
        text: &str,
        voice_preset: &str,
        speed: f32,
        out_wav: &Path,
    ) -> QuoteResult<()> {
        // SAPI Rate ranges from -10 to +10 (0 = 1.0x)
        let sapi_rate = (((speed - 1.0) * 6.0).round() as i32).clamp(-6, 6);
        let prefer_female = voice_preset.to_ascii_lowercase().contains("female")
            || voice_preset.to_ascii_lowercase().contains("soft");
        let escaped_text = text.replace('\'', "''").replace('\r', " ").replace('\n', " ");
        let escaped_out = out_wav.to_string_lossy().replace('\'', "''");

        let ps = format!(
            "Add-Type -AssemblyName System.Speech; \
             $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             $s.Rate = {sapi_rate}; \
             $gender = if ({}) {{ [System.Speech.Synthesis.VoiceGender]::Female }} else {{ [System.Speech.Synthesis.VoiceGender]::Male }}; \
             try {{ $s.SelectVoiceByHints($gender) }} catch {{}}; \
             $s.SetOutputToWaveFile('{escaped_out}'); \
             $s.Speak('{escaped_text}'); \
             $s.Dispose();",
            if prefer_female { "$true" } else { "$false" }
        );

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW);
        let status = cmd.status()?;
        if !status.success() {
            return Err(QuoteError::Media("Windows SAPI gagal mensintesis suara".into()));
        }
        Ok(())
    }

    /// Applies pitch shift & normalization into a clean 48kHz stereo WAV ready for FFmpeg mixing.
    fn post_process_audio(
        engine_dir: &Path,
        input_path: &Path,
        out_dir: &Path,
        speed: f32,
        pitch_semitones: i32,
    ) -> QuoteResult<PathBuf> {
        let ffmpeg = resolve_ffmpeg_bin(engine_dir);
        let out_wav = out_dir.join(format!("voice_proc_{}.wav", Uuid::new_v4().simple()));

        let mut filters = Vec::new();
        if pitch_semitones != 0 {
            let factor = 2.0f64.powf(pitch_semitones as f64 / 12.0);
            let inv = (1.0 / factor).clamp(0.5, 2.0);
            filters.push(format!("asetrate=48000*{factor:.4},aresample=48000,atempo={inv:.4}"));
        }
        if (speed - 1.0).abs() > 0.02 {
            filters.push(format!("atempo={:.3}", speed.clamp(0.5, 2.0)));
        }
        filters.push("aresample=48000".into());

        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-y", "-i"])
            .arg(input_path)
            .args(["-af", &filters.join(","), "-ac", "2", "-ar", "48000"])
            .arg(&out_wav);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd.output();
        match output {
            Ok(o) if o.status.success() && out_wav.is_file() => Ok(out_wav),
            _ => Ok(input_path.to_path_buf()),
        }
    }
}

pub fn probe_audio_duration(engine_dir: &Path, path: &Path) -> Option<f64> {
    let ffprobe = resolve_ffprobe_bin(engine_dir);
    let mut cmd = Command::new(&ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse::<f64>().ok().filter(|d| *d > 0.1)
}

fn generate_silent_wav(engine_dir: &Path, out_wav: &Path, duration_s: f64) -> QuoteResult<()> {
    let ffmpeg = resolve_ffmpeg_bin(engine_dir);
    let mut cmd = Command::new(&ffmpeg);
    cmd.args([
        "-y",
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=48000:cl=stereo",
        "-t",
        &format!("{duration_s:.2}"),
    ])
    .arg(out_wav);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let status = cmd.status();
    if status.map(|s| s.success()).unwrap_or(false) && out_wav.is_file() {
        return Ok(());
    }
    // Minimal 44-byte valid PCM WAV fallback if FFmpeg is absent in unit test environment
    let sample_rate: u32 = 16000;
    let num_samples = (sample_rate as f64 * duration_s.min(10.0)) as u32;
    let data_bytes = num_samples * 2;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    buf.resize(44 + data_bytes as usize, 0);
    fs::write(out_wav, buf)?;
    Ok(())
}

fn map_profile_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<QuoteVoiceProfile> {
    Ok(QuoteVoiceProfile {
        id: r.get(0)?,
        name: r.get(1)?,
        gender: r.get(2)?,
        style: r.get(3)?,
        language: r.get(4)?,
        provider: r.get(5)?,
        provider_voice_id: r.get(6)?,
        speed: r.get(7)?,
        pitch: r.get(8)?,
        sample_path: r.get(9)?,
        consent_confirmed: r.get::<_, i64>(10)? != 0,
        is_builtin: r.get::<_, i64>(11)? != 0,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}
