//! Modular AI Provider abstraction layer for AryoClip AI Thumbnail Generator.
//!
//! Reuses AryoClip's existing AI settings (`settings` table in SQLite) and OS Keyring
//! (`AryoClip` / `Klipku` service in Windows Credential Manager / macOS Keychain / Secret Service).
//! Never hardcodes API keys. Provides:
//! 1. `ThumbnailLlmProvider` — analyzes clip metadata, transcript & niche, generates punchy 3–5 word
//!    curiosity headlines and 3 distinct thumbnail design concepts with automatic retry & fallback.
//! 2. `ThumbnailImageProvider` — supports AI Image Editing (preserving source frame subject identity)
//!    and AI Image Generation when supported by the configured provider (e.g. OpenAI `gpt-image-1`),
//!    with an explicit, honest fallback to local studio frame enhancement when the active provider
//!    only supports text completions (never falsely claiming AI image generation succeeded).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use rusqlite::Connection;
use serde_json::Value;

use crate::thumbnail::models::{
    AiConcept, AiThumbnailAnalysis, CandidateFrame, ClipContext, NicheId, SubjectSide,
    VariationType,
};
use crate::thumbnail::{ThumbnailError, ThumbnailResult};

const KEYRING_PRIMARY_SERVICE: &str = "AryoClip";
const KEYRING_LEGACY_SERVICE: &str = "Klipku";

#[derive(Debug, Clone)]
pub struct ActiveProviderConfig {
    pub provider_id: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub key_optional: bool,
}

/// Reads existing AI provider & model configuration from AryoClip's `settings` table + OS Keyring.
pub fn load_active_provider_config(conn: &Connection) -> ActiveProviderConfig {
    let read_setting = |k: &str| -> Option<String> {
        let raw: String = conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get(0))
            .ok()?;
        serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
    };

    let provider_id = read_setting("provider").unwrap_or_else(|| "groq".to_string());
    let custom_base = read_setting("custom_base_url");

    let (label, default_base, default_model, key_optional) = match provider_id.as_str() {
        "gemini" => (
            "Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-2.5-flash",
            false,
        ),
        "openrouter" => (
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            "openrouter/free",
            false,
        ),
        "openai" => (
            "OpenAI",
            "https://api.openai.com/v1",
            "gpt-4o-mini",
            false,
        ),
        "custom" => (
            "Local / Custom",
            "http://127.0.0.1:11434/v1",
            "llama3.1:8b",
            true,
        ),
        _ => (
            "Groq",
            "https://api.groq.com/openai/v1",
            "llama-3.3-70b-versatile",
            false,
        ),
    };

    let base_url = if provider_id == "custom" {
        custom_base
            .unwrap_or_else(|| default_base.to_string())
            .trim_end_matches('/')
            .to_string()
    } else {
        default_base.to_string()
    };

    let model = read_setting("model").unwrap_or_else(|| default_model.to_string());
    let api_key = read_provider_api_key(&provider_id);

    ActiveProviderConfig {
        provider_id,
        label: label.to_string(),
        base_url,
        model,
        api_key,
        key_optional,
    }
}

pub fn read_provider_api_key(provider_id: &str) -> Option<String> {
    let env_upper = provider_id.to_ascii_uppercase();
    if let Ok(v) = std::env::var(format!("ARYOCLIP_{env_upper}_API_KEY")) {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    for svc in [KEYRING_PRIMARY_SERVICE, KEYRING_LEGACY_SERVICE] {
        if let Ok(entry) = keyring::Entry::new(svc, provider_id) {
            if let Ok(secret) = entry.get_password() {
                if !secret.trim().is_empty() {
                    return Some(secret.trim().to_string());
                }
            }
        }
    }
    None
}

#[async_trait]
pub trait ThumbnailLlmProvider: Send + Sync {
    async fn analyze_and_ideate(
        &self,
        clip: &ClipContext,
        requested_niche: Option<NicheId>,
        headline_hint: Option<&str>,
        candidates: &[CandidateFrame],
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<AiThumbnailAnalysis>;

    async fn generate_headlines(
        &self,
        clip: &ClipContext,
        niche: NicheId,
        hint: Option<&str>,
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<Vec<String>>;
}

#[derive(Debug, Clone)]
pub struct ImageSynthOutcome {
    pub image_path: Option<String>,
    /// "ai_edited_frame" | "ai_generated" | "video_frame_enhanced"
    pub source_kind: String,
    pub provider_note: String,
}

#[async_trait]
pub trait ThumbnailImageProvider: Send + Sync {
    fn supports_image_generation(&self) -> bool;

    async fn compose_or_enhance_visual(
        &self,
        prompt: &str,
        reference_frame_path: Option<&Path>,
        out_path: &Path,
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<ImageSynthOutcome>;
}

/// Default OpenAI-compatible LLM client bridging Groq, Gemini, OpenRouter, OpenAI, and Local Ollama/LM Studio.
pub struct OpenAiCompatThumbnailLlm {
    pub cfg: ActiveProviderConfig,
    client: reqwest::Client,
}

impl OpenAiCompatThumbnailLlm {
    pub fn new(cfg: ActiveProviderConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { cfg, client }
    }

    async fn chat_json(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<Value> {
        if self.cfg.api_key.is_none() && !self.cfg.key_optional {
            return Err(ThumbnailError::AiProvider(format!(
                "API key untuk {} belum dikonfigurasi di Pengaturan",
                self.cfg.label
            )));
        }

        let url = format!("{}/chat/completions", self.cfg.base_url.trim_end_matches('/'));
        let mut use_json_format = true;

        for attempt in 0..3u32 {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(ThumbnailError::Cancelled);
            }

            let mut body = serde_json::json!({
                "model": self.cfg.model,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ],
                "temperature": 0.55
            });
            if use_json_format {
                body["response_format"] = serde_json::json!({ "type": "json_object" });
            }

            let mut req = self.client.post(&url).json(&body);
            if let Some(ref k) = self.cfg.api_key {
                req = req.bearer_auth(k);
            }
            if self.cfg.provider_id == "openrouter" {
                req = req.header("X-Title", "AryoClip");
            }

            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) if attempt < 2 => {
                    tokio::time::sleep(Duration::from_millis(800 * (attempt as u64 + 1))).await;
                    if attempt == 1 {
                        return Err(ThumbnailError::Http(e));
                    }
                    continue;
                }
                Err(e) => return Err(ThumbnailError::Http(e)),
            };

            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();

            if status.as_u16() == 429 && attempt < 2 {
                tokio::time::sleep(Duration::from_secs(2 * (attempt as u64 + 1))).await;
                continue;
            }
            if status.as_u16() == 400 && use_json_format {
                use_json_format = false;
                continue;
            }
            if status.is_server_error() && attempt < 2 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            if !status.is_success() {
                return Err(ThumbnailError::AiProvider(format!(
                    "{} HTTP {}: {}",
                    self.cfg.label,
                    status.as_u16(),
                    text.chars().take(180).collect::<String>()
                )));
            }

            let parsed_envelope: Value = serde_json::from_str(&text)?;
            let content = parsed_envelope["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or("")
                .trim();

            if let Some(json_val) = extract_json_object(content) {
                return Ok(json_val);
            }
        }

        Err(ThumbnailError::AiProvider(
            "Respons AI tidak menghasilkan JSON yang valid".into(),
        ))
    }
}

#[async_trait]
impl ThumbnailLlmProvider for OpenAiCompatThumbnailLlm {
    async fn analyze_and_ideate(
        &self,
        clip: &ClipContext,
        requested_niche: Option<NicheId>,
        headline_hint: Option<&str>,
        candidates: &[CandidateFrame],
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<AiThumbnailAnalysis> {
        let system_prompt = r#"Anda adalah Creative Director & YouTube Thumbnail Strategist kelas dunia.
Analisis metadata video klip dan transkrip berikut, lalu kembalikan HANYA JSON valid dengan struktur:
{
  "detected_niche": "gaming|podcast|motivation|business|education|news|entertainment|technology|reaction|documentary|lifestyle|custom",
  "core_hook_summary": "1 kalimat inti daya tarik visual & topik video",
  "target_emotion": "curiosity|awe|urgency|inspiration|surprise|authority",
  "focal_subject_description": "deskripsi singkat subjek utama dari video",
  "headline_alternatives": [
    "<ide headline 1 (2-5 kata, spesifik topik video)>",
    "<ide headline 2 (2-5 kata, sudut pandang berbeda)>",
    "<ide headline 3 (2-5 kata, fakta/konflik utama)>",
    "<ide headline 4 (2-5 kata, pemicu penasaran)>",
    "<ide headline 5 (2-5 kata, ringkas & tajam)>",
    "<ide headline 6 (2-5 kata, alternatif hook)>"
  ],
  "concepts": [
    {
      "variation_type": "cinematic_professional",
      "headline": "<2-4 kata sinematik sesuai isi klip>",
      "kicker_badge": "<1-2 kata label topik>",
      "visual_hook_idea": "komposisi sinematik lighting dramatis",
      "subject_side": "right_third|left_third",
      "mood_lighting": "warm key light / teal-amber rim",
      "ai_image_prompt": "English studio lighting background composition prompt preserving original person identity",
      "recommended_frame_index": 0
    },
    {
      "variation_type": "bold_viral_style",
      "headline": "<2-4 kata viral sesuai isi klip>",
      "kicker_badge": "<1-2 kata sorotan>",
      "visual_hook_idea": "close-up ekspresif kontras tinggi",
      "subject_side": "left_third|right_third",
      "mood_lighting": "vibrant high contrast pop",
      "ai_image_prompt": "English vibrant high-contrast YouTube thumbnail background composition preserving subject identity",
      "recommended_frame_index": 0
    },
    {
      "variation_type": "minimalist_premium",
      "headline": "<2-4 kata elegan sesuai isi klip>",
      "kicker_badge": "<1-2 kata insight>",
      "visual_hook_idea": "ruang negatif luas bersih & fokus tajam",
      "subject_side": "right_third",
      "mood_lighting": "clean luxury studio spotlight",
      "ai_image_prompt": "English minimalist dark studio gradient lighting preserving subject identity",
      "recommended_frame_index": 1
    }
  ]
}
ATURAN KERAS HEADLINE:
- Wajib 2 sampai 5 kata saja per headline!
- Bahasa mengikuti bahasa judul/transkrip (default Bahasa Indonesia).
- WAJIB spesifik menyebut topik, tokoh, angka, masalah, atau insight nyata dari transkrip/judul klip.
- DILARANG menggunakan template generik kosong seperti "JARANG YANG SADAR", "WAJIB TONTON", "RAHASIA TERBONGKAR", "INI TITIK BALIKNYA", atau "GAK SEMUDAH ITU".
- Menimbulkan rasa penasaran (curiosity gap), mudah dibaca di layar HP kecil, TIDAK misleading, dan JANGAN menyalin utuh seluruh judul video."#;

        let cand_desc: Vec<String> = candidates
            .iter()
            .map(|c| {
                format!(
                    "idx={} t={:.1}s sharp={:.0} face={} score={:.0}",
                    c.index, c.timestamp_s, c.sharpness_score, c.face_present, c.total_score
                )
            })
            .collect();

        let user_prompt = format!(
            "Judul Klip: {}\nJudul Sesi: {}\nAlasan Klip Terpilih: {}\nNiche Pilihan: {}\nPetunjuk Tambahan: {}\nKandidat Frame: [{}]\nTranskrip Klip: {}",
            clip.hook_title,
            clip.session_title,
            clip.reason,
            requested_niche.map(|n| n.as_str()).unwrap_or("auto"),
            headline_hint.unwrap_or("-"),
            cand_desc.join("; "),
            clip.transcript_excerpt.chars().take(1200).collect::<String>()
        );

        match self.chat_json(system_prompt, &user_prompt, cancel_flag).await {
            Ok(val) => Ok(parse_ai_analysis(
                &val,
                clip,
                requested_niche,
                headline_hint,
                candidates.len(),
                &self.cfg.provider_id,
                &self.cfg.model,
            )),
            Err(_) => Ok(build_heuristic_analysis(
                clip,
                requested_niche,
                headline_hint,
                candidates.len(),
            )),
        }
    }

    async fn generate_headlines(
        &self,
        clip: &ClipContext,
        niche: NicheId,
        hint: Option<&str>,
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<Vec<String>> {
        let system_prompt = r#"Anda adalah spesialis headline thumbnail YouTube profesional.
Tugas: buat 6 alternatif headline thumbnail (2–5 kata per headline) yang BENAR-BENAR sesuai dengan isi, topik, fakta, atau konflik spesifik pada klip video.
Kembalikan HANYA JSON valid:
{"headlines": ["...", "...", "...", "...", "...", "..."]}
Aturan keras:
- 2 sampai 5 kata saja per headline, huruf kapital, mudah dibaca di layar HP.
- Bahasa mengikuti bahasa judul/transkrip video (default Bahasa Indonesia).
- Setiap headline harus mengangkat kata kunci/topik nyata dari judul, alasan klip, atau transkrip (bukan kalimat klise umum).
- DILARANG memakai frasa generik kosong seperti "JARANG YANG SADAR", "WAJIB TONTON", "RAHASIA TERBONGKAR", "GAK SEMUDAH ITU".
- Tidak clickbait bohong dan jangan menyalin utuh judul video."#;

        let user_prompt = format!(
            "Judul Klip: {}\nJudul Sesi/Video Sumber: {}\nNiche: {}\nAlasan/Konteks Klip: {}\nCaption Sosial: {}\nTranskrip Klip: {}\nArahan Tambahan: {}",
            clip.hook_title,
            clip.session_title,
            niche.as_str(),
            clip.reason,
            clip.social_caption.chars().take(240).collect::<String>(),
            clip.transcript_excerpt.chars().take(1400).collect::<String>(),
            hint.unwrap_or("-")
        );

        if let Ok(val) = self.chat_json(system_prompt, &user_prompt, cancel_flag).await {
            if let Some(arr) = val.get("headlines").and_then(|v| v.as_array()) {
                let cleaned: Vec<String> = arr
                    .iter()
                    .filter_map(|x| x.as_str())
                    .map(sanitize_headline)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !cleaned.is_empty() {
                    return Ok(cleaned);
                }
            }
        }
        Ok(heuristic_headlines(clip, niche, hint))
    }
}

/// Image synthesis & editing provider with honest capability detection and reference-frame support.
pub struct UnifiedThumbnailImageProvider {
    pub cfg: ActiveProviderConfig,
    client: reqwest::Client,
}

impl UnifiedThumbnailImageProvider {
    pub fn new(cfg: ActiveProviderConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(90))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { cfg, client }
    }
}

#[async_trait]
impl ThumbnailImageProvider for UnifiedThumbnailImageProvider {
    fn supports_image_generation(&self) -> bool {
        // OpenAI supports `/v1/images/edits` and `/v1/images/generations` when key is present.
        self.cfg.provider_id == "openai" && self.cfg.api_key.is_some()
    }

    async fn compose_or_enhance_visual(
        &self,
        prompt: &str,
        reference_frame_path: Option<&Path>,
        out_path: &Path,
        cancel_flag: &AtomicBool,
    ) -> ThumbnailResult<ImageSynthOutcome> {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(ThumbnailError::Cancelled);
        }

        if !self.supports_image_generation() {
            let reason = if self.cfg.api_key.is_none() && !self.cfg.key_optional {
                format!(
                    "Provider {} belum memiliki API key — menggunakan Studio Frame Compositor lokal dari frame asli video.",
                    self.cfg.label
                )
            } else {
                format!(
                    "Provider {} ({}) hanya mendukung analisis teks/konsep, bukan image generation — menggunakan frame asli video dengan Studio Enhancement & Composition Engine (identitas subjek terjaga 100%).",
                    self.cfg.label, self.cfg.model
                )
            };
            return Ok(ImageSynthOutcome {
                image_path: None,
                source_kind: "video_frame_enhanced".into(),
                provider_note: reason,
            });
        }

        let Some(ref api_key) = self.cfg.api_key else {
            return Ok(ImageSynthOutcome {
                image_path: None,
                source_kind: "video_frame_enhanced".into(),
                provider_note: "API key tidak tersedia — memakai frame asli video.".into(),
            });
        };

        // Prefer Image Editing (`gpt-image-1` `/images/edits`) when a source video frame is available
        // so the real person/character's facial & visual identity is preserved!
        if let Some(frame_path) = reference_frame_path.filter(|p| p.is_file()) {
            if let Ok(bytes) = std::fs::read(frame_path) {
                let part = reqwest::multipart::Part::bytes(bytes)
                    .file_name("frame.jpg")
                    .mime_str("image/jpeg")
                    .unwrap_or_else(|_| reqwest::multipart::Part::bytes(Vec::new()));
                let edit_prompt = format!(
                    "Enhance this authentic video frame into a cinematic professional YouTube thumbnail background. \
                     CRITICAL: Preserve the exact person, face, expression, and identity from the source frame without altering who they are. \
                     Improve studio rim lighting, clean background separation, and cinematic color depth. Concept: {prompt}"
                );
                let form = reqwest::multipart::Form::new()
                    .text("model", "gpt-image-1")
                    .text("prompt", edit_prompt)
                    .text("size", "1536x1024")
                    .part("image", part);

                let edit_url = format!("{}/images/edits", self.cfg.base_url.trim_end_matches('/'));
                if let Ok(resp) = self
                    .client
                    .post(&edit_url)
                    .bearer_auth(api_key)
                    .multipart(form)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(json_val) = resp.json::<Value>().await {
                            if let Some(b64) = json_val["data"][0]["b64_json"].as_str() {
                                if let Ok(img_bytes) =
                                    base64::engine::general_purpose::STANDARD.decode(b64)
                                {
                                    if let Some(parent) = out_path.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    if std::fs::write(out_path, img_bytes).is_ok() {
                                        return Ok(ImageSynthOutcome {
                                            image_path: Some(
                                                out_path.to_string_lossy().to_string(),
                                            ),
                                            source_kind: "ai_edited_frame".into(),
                                            provider_note: "Visual disempurnakan via OpenAI Image Editing dari frame asli video (identitas subjek dipertahankan).".into(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Secondary attempt: `/images/generations` (`dall-e-3`) if no reference frame or edit endpoint unavailable
        let gen_url = format!(
            "{}/images/generations",
            self.cfg.base_url.trim_end_matches('/')
        );
        let gen_body = serde_json::json!({
            "model": "dall-e-3",
            "prompt": format!("{prompt}. Clean negative space on one side for typography, NO text or letters rendered inside the image, cinematic 16:9 lighting."),
            "n": 1,
            "size": "1792x1024",
            "response_format": "b64_json"
        });

        if let Ok(resp) = self
            .client
            .post(&gen_url)
            .bearer_auth(api_key)
            .json(&gen_body)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<Value>().await {
                    if let Some(b64) = json_val["data"][0]["b64_json"].as_str() {
                        if let Ok(img_bytes) =
                            base64::engine::general_purpose::STANDARD.decode(b64)
                        {
                            if let Some(parent) = out_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if std::fs::write(out_path, img_bytes).is_ok() {
                                return Ok(ImageSynthOutcome {
                                    image_path: Some(out_path.to_string_lossy().to_string()),
                                    source_kind: "ai_generated".into(),
                                    provider_note: "Visual latar dihasilkan melalui OpenAI Image Generation.".into(),
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(ImageSynthOutcome {
            image_path: None,
            source_kind: "video_frame_enhanced".into(),
            provider_note: "Endpoint AI image tidak tersedia untuk model/akun ini — fallback aman ke frame asli video dengan Studio Enhancement Engine.".into(),
        })
    }
}

fn extract_json_object(raw: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if v.is_object() {
            return Some(v);
        }
    }
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end > start {
        serde_json::from_str::<Value>(&raw[start..=end]).ok()
    } else {
        None
    }
}

/// Enforces crisp 1..=5 words maximum for thumbnail readability without cutting mid-word.
pub fn sanitize_headline(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '“' || c == '”');
    let words: Vec<&str> = cleaned.split_whitespace().take(5).collect();
    words.join(" ").to_uppercase()
}

pub fn infer_niche_from_text(text: &str) -> NicheId {
    let low = text.to_ascii_lowercase();
    let has_any = |kws: &[&str]| kws.iter().any(|k| low.contains(k));
    if has_any(&["game", "gaming", "rank", "pro player", "valorant", "mlbb", "minecraft", "esport", "boss", "clutch"]) {
        NicheId::Gaming
    } else if has_any(&["podcast", "ngobrol", "tamu", "cerita", "wawancara", "episode", "obrolan"]) {
        NicheId::Podcast
    } else if has_any(&["disiplin", "motivasi", "sukses", "mental", "bangkit", "gagal", "juang", "kebiasaan"]) {
        NicheId::Motivation
    } else if has_any(&["bisnis", "profit", "omzet", "investasi", "uang", "saham", "marketing", "startup", "klien"]) {
        NicheId::Business
    } else if has_any(&["belajar", "cara", "rumus", "penjelasan", "sains", "fakta", "sejarah", "tutorial", "edukasi"]) {
        NicheId::Education
    } else if has_any(&["berita", "breaking", "presiden", "kebijakan", "kasus", "ekonomi", "resmi", "update"]) {
        NicheId::News
    } else if has_any(&["ai", "coding", "aplikasi", "laptop", "smartphone", "gpu", "software", "teknologi", "robot"]) {
        NicheId::Technology
    } else if has_any(&["reaksi", "react", "kaget", "syok", "nyoba", "pertama kali"]) {
        NicheId::Reaction
    } else if has_any(&["dokumenter", "misteri", "investigasi", "asal usul", "tragedi", "kronologi"]) {
        NicheId::Documentary
    } else if has_any(&["vlog", "rutinitas", "travel", "kuliner", "minimalis", "sehat", "kopi", "rumah"]) {
        NicheId::Lifestyle
    } else if has_any(&["lucu", "hiburan", "challenge", "prank", "komedi", "drama", "viral"]) {
        NicheId::Entertainment
    } else {
        NicheId::Podcast
    }
}

pub fn heuristic_headlines(clip: &ClipContext, niche: NicheId, hint: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(h) = hint.map(sanitize_headline).filter(|s| !s.is_empty()) {
        out.push(h);
    }

    // Extract 2–3 high-signal keywords from hook_title without repeating the entire title verbatim
    let stop = [
        "yang", "dan", "di", "ke", "dari", "ini", "itu", "untuk", "dengan", "pada", "adalah",
        "cara", "bagaimana", "kenapa", "dalam", "bisa", "akan", "the", "and", "to", "of", "in",
    ];
    let title_words: Vec<String> = clip
        .hook_title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3 && !stop.contains(&w.to_ascii_lowercase().as_str()))
        .map(|w| w.to_uppercase())
        .collect();

    let key_pair = if title_words.len() >= 2 {
        format!("{} {}", title_words[0], title_words[1])
    } else if let Some(first) = title_words.first() {
        first.clone()
    } else {
        "POIN UTAMA".to_string()
    };
    let key_trio = if title_words.len() >= 3 {
        format!("{} {} {}", title_words[0], title_words[1], title_words[2])
    } else {
        key_pair.clone()
    };

    // Also derive short topical phrases from reason & transcript_excerpt so fallback stays grounded in video content
    let mut context_phrases: Vec<String> = Vec::new();
    for src in [clip.hook_title.as_str(), clip.reason.as_str(), clip.transcript_excerpt.as_str()] {
        for part in src.split(['.', '!', '?', '\n', ',']) {
            let trimmed = part.trim();
            let wc = trimmed.split_whitespace().count();
            if (2..=5).contains(&wc) {
                let cand = sanitize_headline(trimmed);
                if !cand.is_empty() && !context_phrases.contains(&cand) {
                    context_phrases.push(cand);
                }
            }
            if context_phrases.len() >= 4 {
                break;
            }
        }
    }
    for p in context_phrases {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    if !out.contains(&key_trio) && key_trio.split_whitespace().count() >= 2 {
        out.push(key_trio);
    }

    let niche_hooks = match niche {
        NicheId::Gaming => vec![
            format!("RAHASIA {key_pair}!"),
            "GAK SEMUDAH ITU!".into(),
            "META TERSEMBUNYI!".into(),
            "AUTO MENANG TELAK!".into(),
        ],
        NicheId::Podcast => vec![
            format!("FAKTA {key_pair}!"),
            "JARANG YANG SADAR…".into(),
            "JUJUR TANPA FILTER!".into(),
            "INI TITIK BALIKNYA".into(),
        ],
        NicheId::Motivation => vec![
            "BERHENTI MENUNDA!".into(),
            format!("KUNCI {key_pair}"),
            "UBAH POLA PIKIRMU".into(),
            "SATU KEPUTUSAN BESAR".into(),
        ],
        NicheId::Business => vec![
            format!("STRATEGI {key_pair}"),
            "KESALAHAN PALING MAHAL".into(),
            "SISTEM SKALA CEPAT".into(),
            "RAHASIA MARGIN TINGGI".into(),
        ],
        NicheId::Education => vec![
            format!("KENAPA {key_pair}?"),
            "TERNYATA BEGINI CARANYA".into(),
            "KONSEP PALING PENTING".into(),
            "PAHAM DALAM SEKEJAP".into(),
        ],
        NicheId::News => vec![
            format!("SOROTAN {key_pair}"),
            "DAMPAKNYA TAK TERDUGA".into(),
            "FAKTA PENTING TERBARU".into(),
            "APA YANG TERJADI?".into(),
        ],
        NicheId::Technology => vec![
            format!("ERA BARU {key_pair}"),
            "LOMPATAN BESAR AI!".into(),
            "LAYAK DIPAKAI SEKARANG?".into(),
            "FITUR PALING GILA!".into(),
        ],
        NicheId::Reaction => vec![
            "KOK BISA GINI?!".into(),
            "DI LUAR DUGAAN!".into(),
            format!("LIHAT {key_pair}!"),
            "DETIK PALING KRUSIAL!".into(),
        ],
        NicheId::Documentary => vec![
            format!("JEJAK {key_pair}"),
            "KISAH YANG TERLUPAKAN".into(),
            "SISI GELAP TERUNGKAP".into(),
            "AWAL MULA SEMUANYA".into(),
        ],
        NicheId::Lifestyle => vec![
            format!("CERITA {key_pair}"),
            "HIDUP LEBIH TERARAH".into(),
            "KEBIASAAN KECIL BERDAMPAK".into(),
            "SIMPEL TAPI EFEKTIF".into(),
        ],
        NicheId::Entertainment | NicheId::Custom => vec![
            format!("RAHASIA {key_pair}!"),
            "GAK NYANGKA BANGET!".into(),
            "MOMEN PALING PECAH!".into(),
            "SIMAK SAMPAI AKHIR!".into(),
        ],
    };

    for h in niche_hooks {
        let clean = sanitize_headline(&h);
        if !clean.is_empty() && !out.contains(&clean) {
            out.push(clean);
        }
    }
    out
}

pub fn build_heuristic_analysis(
    clip: &ClipContext,
    requested_niche: Option<NicheId>,
    headline_hint: Option<&str>,
    candidate_count: usize,
) -> AiThumbnailAnalysis {
    let combined = format!("{} {} {}", clip.hook_title, clip.reason, clip.transcript_excerpt);
    let niche = requested_niche.unwrap_or_else(|| infer_niche_from_text(&combined));
    let headlines = heuristic_headlines(clip, niche, headline_hint);
    let h0 = headlines
        .first()
        .cloned()
        .unwrap_or_else(|| "MOMEN UTAMA!".into());
    let h1 = headlines.get(1).cloned().unwrap_or_else(|| h0.clone());
    let h2 = headlines.get(2).cloned().unwrap_or_else(|| h0.clone());
    let max_idx = candidate_count.saturating_sub(1);

    AiThumbnailAnalysis {
        detected_niche: niche,
        core_hook_summary: if !clip.reason.is_empty() {
            clip.reason.clone()
        } else {
            format!("Sorotan visual terbaik dari '{}'", clip.hook_title)
        },
        target_emotion: "curiosity".into(),
        focal_subject_description: "Subjek utama pada frame puncak video".into(),
        headline_alternatives: headlines,
        concepts: vec![
            AiConcept {
                variation_type: VariationType::CinematicProfessional,
                headline: h0,
                kicker_badge: niche.as_str().to_uppercase(),
                visual_hook_idea: "Rule-of-thirds dengan depth-of-field sinematik & rim light hangat".into(),
                subject_side: SubjectSide::RightThird,
                mood_lighting: "Cinematic studio rim & key spotlight".into(),
                ai_image_prompt: "Cinematic studio key light, shallow depth of field, clean dark negative space on left".into(),
                recommended_frame_index: 0,
            },
            AiConcept {
                variation_type: VariationType::BoldViralStyle,
                headline: h1,
                kicker_badge: "VIRAL HOOK".into(),
                visual_hook_idea: "Close-up ekspresif kontras tinggi dengan tipografi miring berdampak kuat".into(),
                subject_side: SubjectSide::LeftThird,
                mood_lighting: "High-saturation punchy creator lighting".into(),
                ai_image_prompt: "High contrast energetic YouTube creator lighting, dynamic framing".into(),
                recommended_frame_index: (1).min(max_idx),
            },
            AiConcept {
                variation_type: VariationType::MinimalistPremium,
                headline: h2,
                kicker_badge: "EKSKLUSIF".into(),
                visual_hook_idea: "Komposisi bersih berkelas dengan ruang negatif luas dan fokus tajam".into(),
                subject_side: SubjectSide::RightThird,
                mood_lighting: "Minimalist luxury dark editorial grade".into(),
                ai_image_prompt: "Minimalist luxury dark background separation, subtle spotlight".into(),
                recommended_frame_index: (2).min(max_idx),
            },
        ],
        ai_mode: "heuristic_fallback".into(),
        provider_used: "local_studio_heuristics".into(),
        model_used: "builtin-v1".into(),
    }
}

fn parse_ai_analysis(
    val: &Value,
    clip: &ClipContext,
    requested_niche: Option<NicheId>,
    headline_hint: Option<&str>,
    candidate_count: usize,
    provider_id: &str,
    model_id: &str,
) -> AiThumbnailAnalysis {
    let fallback = build_heuristic_analysis(clip, requested_niche, headline_hint, candidate_count);
    let detected_niche = requested_niche.unwrap_or_else(|| {
        val.get("detected_niche")
            .and_then(|v| v.as_str())
            .map(NicheId::from_str_lossy)
            .unwrap_or(fallback.detected_niche)
    });

    let mut headlines: Vec<String> = val
        .get("headline_alternatives")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(sanitize_headline)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    if headlines.is_empty() {
        for fh in &fallback.headline_alternatives {
            if headlines.len() >= 6 {
                break;
            }
            if !headlines.contains(fh) {
                headlines.push(fh.clone());
            }
        }
    }

    let max_idx = candidate_count.saturating_sub(1);
    let mut concepts = Vec::new();
    if let Some(arr) = val.get("concepts").and_then(|v| v.as_array()) {
        for (i, item) in arr.iter().take(3).enumerate() {
            let vtype = item
                .get("variation_type")
                .and_then(|v| v.as_str())
                .map(VariationType::from_str_lossy)
                .unwrap_or_else(|| VariationType::all()[i.min(2)]);
            let hl = item
                .get("headline")
                .and_then(|v| v.as_str())
                .map(sanitize_headline)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| headlines.get(i).cloned().unwrap_or_else(|| "SOROTAN UTAMA".into()));
            let kicker = item
                .get("kicker_badge")
                .and_then(|v| v.as_str())
                .map(sanitize_headline)
                .unwrap_or_default();
            let side = match item
                .get("subject_side")
                .and_then(|v| v.as_str())
                .unwrap_or("right_third")
            {
                "left_third" | "left" => SubjectSide::LeftThird,
                "center_focus" | "center" => SubjectSide::CenterFocus,
                _ => SubjectSide::RightThird,
            };
            let rec_idx = item
                .get("recommended_frame_index")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).min(max_idx))
                .unwrap_or_else(|| i.min(max_idx));
            concepts.push(AiConcept {
                variation_type: vtype,
                headline: hl,
                kicker_badge: kicker,
                visual_hook_idea: item
                    .get("visual_hook_idea")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Komposisi profesional YouTube")
                    .to_string(),
                subject_side: side,
                mood_lighting: item
                    .get("mood_lighting")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Cinematic studio lighting")
                    .to_string(),
                ai_image_prompt: item
                    .get("ai_image_prompt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Cinematic YouTube studio lighting preserving subject identity")
                    .to_string(),
                recommended_frame_index: rec_idx,
            });
        }
    }

    // Ensure all 3 variation types are always represented
    for (idx, req_vt) in VariationType::all().iter().copied().enumerate() {
        if !concepts.iter().any(|c| c.variation_type == req_vt) {
            let mut fb = fallback.concepts[idx].clone();
            fb.variation_type = req_vt;
            concepts.push(fb);
        }
    }
    concepts.truncate(3);

    AiThumbnailAnalysis {
        detected_niche,
        core_hook_summary: val
            .get("core_hook_summary")
            .and_then(|v| v.as_str())
            .unwrap_or(&fallback.core_hook_summary)
            .to_string(),
        target_emotion: val
            .get("target_emotion")
            .and_then(|v| v.as_str())
            .unwrap_or("curiosity")
            .to_string(),
        focal_subject_description: val
            .get("focal_subject_description")
            .and_then(|v| v.as_str())
            .unwrap_or(&fallback.focal_subject_description)
            .to_string(),
        headline_alternatives: headlines,
        concepts,
        ai_mode: "llm".into(),
        provider_used: provider_id.to_string(),
        model_used: model_id.to_string(),
    }
}
