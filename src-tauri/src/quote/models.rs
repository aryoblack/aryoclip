//! Domain models and DTOs for the AI Quote Video Generator subsystem.

use serde::{Deserialize, Serialize};

/// Supported video aspect ratios and their standard HD output dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoRatio {
    #[serde(rename = "9:16")]
    Portrait916,
    #[serde(rename = "16:9")]
    Landscape169,
    #[serde(rename = "1:1")]
    Square11,
}

impl VideoRatio {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Portrait916 => "9:16",
            Self::Landscape169 => "16:9",
            Self::Square11 => "1:1",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.trim() {
            "16:9" | "1920x1080" | "landscape" => Self::Landscape169,
            "1:1" | "1080x1080" | "square" => Self::Square11,
            _ => Self::Portrait916,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Portrait916 => (1080, 1920),
            Self::Landscape169 => (1920, 1080),
            Self::Square11 => (1080, 1080),
        }
    }

    pub fn resolution_str(&self) -> &'static str {
        match self {
            Self::Portrait916 => "1080x1920",
            Self::Landscape169 => "1920x1080",
            Self::Square11 => "1080x1080",
        }
    }
}

/// Subtitle rendering modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleMode {
    WordByWord,
    SentenceBySentence,
    HighlightKeyword,
    KaraokeStyle,
}

impl SubtitleMode {
    pub fn from_str_loose(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "word_by_word" | "word" => Self::WordByWord,
            "sentence_by_sentence" | "sentence" => Self::SentenceBySentence,
            "highlight_keyword" | "highlight" => Self::HighlightKeyword,
            _ => Self::KaraokeStyle,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WordByWord => "word_by_word",
            Self::SentenceBySentence => "sentence_by_sentence",
            Self::HighlightKeyword => "highlight_keyword",
            Self::KaraokeStyle => "karaoke_style",
        }
    }
}

/// 10 built-in quote animation templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteAnimation {
    FadeIn,
    FadeOut,
    Typewriter,
    WordReveal,
    ZoomIn,
    SlideUp,
    SlideLeft,
    CinematicReveal,
    BlurReveal,
    HighlightAnimation,
}

impl QuoteAnimation {
    pub fn from_str_loose(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fade_out" => Self::FadeOut,
            "typewriter" => Self::Typewriter,
            "word_reveal" => Self::WordReveal,
            "zoom_in" => Self::ZoomIn,
            "slide_up" => Self::SlideUp,
            "slide_left" => Self::SlideLeft,
            "cinematic_reveal" | "cinematic" => Self::CinematicReveal,
            "blur_reveal" | "blur" => Self::BlurReveal,
            "highlight_animation" | "highlight" => Self::HighlightAnimation,
            _ => Self::FadeIn,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FadeIn => "fade_in",
            Self::FadeOut => "fade_out",
            Self::Typewriter => "typewriter",
            Self::WordReveal => "word_reveal",
            Self::ZoomIn => "zoom_in",
            Self::SlideUp => "slide_up",
            Self::SlideLeft => "slide_left",
            Self::CinematicReveal => "cinematic_reveal",
            Self::BlurReveal => "blur_reveal",
            Self::HighlightAnimation => "highlight_animation",
        }
    }
}

/// Render job lifecycle statuses (matching batch & queue specification).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    GeneratingQuote,
    GeneratingVoice,
    PreparingVisual,
    Rendering,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::GeneratingQuote => "generating_quote",
            Self::GeneratingVoice => "generating_voice",
            Self::PreparingVisual => "preparing_visual",
            Self::Rendering => "rendering",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "generating_quote" => Self::GeneratingQuote,
            "generating_voice" => Self::GeneratingVoice,
            "preparing_visual" => Self::PreparingVisual,
            "rendering" => Self::Rendering,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }
}

/// Complete configuration for generating a single or batch quote video.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteGenerationInput {
    pub title: Option<String>,
    pub niche: String,
    pub custom_niche: Option<String>,
    pub theme: String,
    pub custom_theme: Option<String>,
    pub language: String,
    pub duration_s: u32,
    pub video_ratio: String,
    pub visual_style: String,
    pub voice_preset: String,
    pub voice_speed: Option<f32>,
    pub voice_pitch: Option<i32>,
    pub voice_profile_id: Option<String>,
    pub subtitle_style: String,
    pub subtitle_font: Option<String>,
    pub subtitle_font_size: Option<u32>,
    pub subtitle_position: Option<String>,
    pub subtitle_keywords: Option<Vec<String>>,
    pub animation_template: Option<String>,
    pub music_style: String,
    pub music_asset_id: Option<String>,
    pub music_volume: Option<f32>,
    pub music_ducking: Option<bool>,
    pub visual_source: Option<String>,
    pub visual_asset_id: Option<String>,
    pub background_blur: Option<u32>,
    pub overlay_darkness: Option<f32>,
    pub template_id: Option<String>,
    pub topic_hint: Option<String>,
    pub fps: Option<u32>,
    pub quantity: Option<u32>,
}

impl Default for QuoteGenerationInput {
    fn default() -> Self {
        Self {
            title: None,
            niche: "Motivasi".into(),
            custom_niche: None,
            theme: "Inspirational".into(),
            custom_theme: None,
            language: "Indonesia".into(),
            duration_s: 30,
            video_ratio: "9:16".into(),
            visual_style: "Cinematic".into(),
            voice_preset: "Male".into(),
            voice_speed: Some(1.0),
            voice_pitch: Some(0),
            voice_profile_id: None,
            subtitle_style: "karaoke_style".into(),
            subtitle_font: Some("Poppins-ExtraBold".into()),
            subtitle_font_size: Some(58),
            subtitle_position: Some("center".into()),
            subtitle_keywords: None,
            animation_template: Some("cinematic_reveal".into()),
            music_style: "Emotional".into(),
            music_asset_id: None,
            music_volume: Some(0.18),
            music_ducking: Some(true),
            visual_source: Some("local".into()),
            visual_asset_id: None,
            background_blur: Some(2),
            overlay_darkness: Some(0.25),
            template_id: None,
            topic_hint: None,
            fps: Some(30),
            quantity: Some(1),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteProject {
    pub id: String,
    pub title: String,
    pub niche: String,
    pub theme: String,
    pub language: String,
    pub duration_s: u32,
    pub video_ratio: String,
    pub visual_style: String,
    pub voice_preset: String,
    pub subtitle_style: String,
    pub music_style: String,
    pub template_id: Option<String>,
    pub status: String,
    pub metadata_json: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteItem {
    pub id: String,
    pub project_id: String,
    pub quote_text: String,
    pub hook: String,
    pub main_message: String,
    pub closing: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub suggested_title: String,
    pub emotional_category: String,
    pub suggested_visual: String,
    pub suggested_music: String,
    pub is_selected: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteStoryboard {
    pub id: String,
    pub project_id: String,
    pub quote_item_id: Option<String>,
    pub total_duration_s: f64,
    pub scene_count: usize,
    pub scenes: Vec<QuoteScene>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteScene {
    pub id: String,
    pub project_id: String,
    pub storyboard_id: Option<String>,
    pub scene_number: u32,
    pub start_s: f64,
    pub end_s: f64,
    pub duration_s: f64,
    pub quote_text: String,
    pub background_visual: String,
    pub animation: String,
    pub text_position: String,
    pub transition: String,
    pub music_cue: String,
    pub voice_segment: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub background_style: String,
    pub font: String,
    pub text_animation: String,
    pub transition: String,
    pub music_style: String,
    pub subtitle_style: String,
    pub color_palette: serde_json::Value,
    pub video_ratio: String,
    pub is_builtin: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteAsset {
    pub id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub asset_type: String,  // "image" | "video" | "audio" | "voice"
    pub source_type: String, // "local" | "online_stock" | "ai_generated" | "procedural"
    pub provider: String,
    pub file_path: String,
    pub source_url: String,
    pub license_info: String,
    pub category: String,
    pub duration_s: f64,
    pub metadata_json: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteVoiceProfile {
    pub id: String,
    pub name: String,
    pub gender: String,
    pub style: String,
    pub language: String,
    pub provider: String,
    pub provider_voice_id: String,
    pub speed: f32,
    pub pitch: i32,
    pub sample_path: String,
    pub consent_confirmed: bool,
    pub is_builtin: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteRenderJob {
    pub id: String,
    pub batch_id: Option<String>,
    pub project_id: String,
    pub quote_item_id: Option<String>,
    pub status: String,
    pub progress: f32,
    pub current_step: String,
    pub output_path: String,
    pub voice_path: String,
    pub subtitle_path: String,
    pub visual_path: String,
    pub music_path: String,
    pub error_message: Option<String>,
    pub retry_count: u32,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteRenderLog {
    pub id: i64,
    pub job_id: String,
    pub level: String,
    pub stage: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteGenerationHistoryEntry {
    pub id: String,
    pub project_id: Option<String>,
    pub niche: String,
    pub theme: String,
    pub language: String,
    pub quote_hash: String,
    pub quote_text: String,
    pub output_path: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteProjectBundle {
    pub project: QuoteProject,
    pub items: Vec<QuoteItem>,
    pub storyboard: Option<QuoteStoryboard>,
    pub jobs: Vec<QuoteRenderJob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteDashboardSummary {
    pub total_projects: i64,
    pub total_rendered_videos: i64,
    pub active_jobs: i64,
    pub failed_jobs: i64,
    pub total_templates: i64,
    pub total_assets: i64,
    pub recent_jobs: Vec<QuoteRenderJob>,
    pub recent_projects: Vec<QuoteProject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchGenerationResult {
    pub batch_id: String,
    pub project_ids: Vec<String>,
    pub job_ids: Vec<String>,
    pub count: usize,
}
