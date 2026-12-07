use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationMode {
    TextToVideo,
    ImageToVideo,
    StockFootage,
    Hybrid,
}

impl GenerationMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TextToVideo => "text_to_video",
            Self::ImageToVideo => "image_to_video",
            Self::StockFootage => "stock_footage",
            Self::Hybrid => "hybrid",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "text_to_video" | "t2v" => Self::TextToVideo,
            "image_to_video" | "i2v" => Self::ImageToVideo,
            "stock_footage" | "stock" => Self::StockFootage,
            _ => Self::Hybrid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BgAspectRatio {
    #[serde(rename = "9:16")]
    Portrait916,
    #[serde(rename = "16:9")]
    Landscape169,
    #[serde(rename = "1:1")]
    Square11,
    #[serde(rename = "4:5")]
    Portrait45,
}

impl BgAspectRatio {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Portrait916 => "9:16",
            Self::Landscape169 => "16:9",
            Self::Square11 => "1:1",
            Self::Portrait45 => "4:5",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim() {
            "16:9" => Self::Landscape169,
            "1:1" => Self::Square11,
            "4:5" => Self::Portrait45,
            _ => Self::Portrait916,
        }
    }

    pub fn dimensions(&self, resolution: &str) -> (u32, u32) {
        let base = match resolution.trim().to_ascii_lowercase().as_str() {
            "720p" => 720u32,
            "2k" | "1440p" => 1440u32,
            "4k" | "2160p" => 2160u32,
            _ => 1080u32,
        };
        match self {
            Self::Portrait916 => (base, (base * 16 / 9) / 2 * 2),
            Self::Landscape169 => ((base * 16 / 9) / 2 * 2, base),
            Self::Square11 => (base, base),
            Self::Portrait45 => (base, (base * 5 / 4) / 2 * 2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionEffect {
    SlowZoomIn,
    SlowZoomOut,
    PanLeft,
    PanRight,
    TiltUp,
    TiltDown,
    KenBurns,
    CinematicPush,
}

impl MotionEffect {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SlowZoomIn => "slow_zoom_in",
            Self::SlowZoomOut => "slow_zoom_out",
            Self::PanLeft => "pan_left",
            Self::PanRight => "pan_right",
            Self::TiltUp => "tilt_up",
            Self::TiltDown => "tilt_down",
            Self::KenBurns => "ken_burns",
            Self::CinematicPush => "cinematic_push",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "slow_zoom_out" => Self::SlowZoomOut,
            "pan_left" => Self::PanLeft,
            "pan_right" => Self::PanRight,
            "tilt_up" => Self::TiltUp,
            "tilt_down" => Self::TiltDown,
            "ken_burns" => Self::KenBurns,
            "cinematic_push" => Self::CinematicPush,
            _ => Self::SlowZoomIn,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EnhancementOptions {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub blur: u32,
    pub vignette: bool,
    pub film_grain: bool,
    pub dark_overlay: f32,
    pub slow_motion: bool,
    pub auto_loop: bool,
}

impl Default for EnhancementOptions {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.06,
            saturation: 1.10,
            blur: 0,
            vignette: true,
            film_grain: false,
            dark_overlay: 0.25,
            slow_motion: false,
            auto_loop: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundIdea {
    pub theme: String,
    pub mood: String,
    pub dominant_colors: Vec<String>,
    pub environment: String,
    pub main_subject: String,
    pub camera_movement: String,
    pub lighting: String,
    pub cinematic_style: String,
    pub footage_keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptBundle {
    pub main_prompt: String,
    pub negative_prompt: String,
    pub camera_movement: String,
    pub lighting_instruction: String,
    pub scene_description: String,
    pub color_grading: String,
    pub motion_description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundProject {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub quote_text: String,
    pub theme: String,
    pub mood: String,
    pub style: String,
    pub generation_mode: String,
    pub aspect_ratio: String,
    pub duration: u32,
    pub resolution: String,
    pub fps: u32,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundScene {
    pub id: String,
    pub background_project_id: String,
    pub scene_number: i64,
    pub scene_description: String,
    pub image_prompt: String,
    pub video_prompt: String,
    pub camera_movement: String,
    pub duration: f64,
    pub transition: String,
    pub asset_path: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundAsset {
    pub id: String,
    pub background_project_id: Option<String>,
    pub scene_id: Option<String>,
    pub asset_type: String,
    pub provider: String,
    pub original_url: String,
    pub local_path: String,
    pub thumbnail_path: String,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub license_metadata: String,
    pub attribution: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundGenerationJob {
    pub id: String,
    pub background_project_id: String,
    pub provider: String,
    pub provider_job_id: String,
    pub generation_type: String,
    pub prompt: String,
    pub status: String,
    pub progress: f32,
    pub error_message: Option<String>,
    pub retry_count: i64,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundProviderSetting {
    pub id: String,
    pub provider_name: String,
    pub provider_type: String,
    pub enabled: bool,
    pub configuration: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundPreset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub prompt_template: String,
    pub settings: Value,
    pub is_default: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerateBackgroundRequest {
    pub quote_project_id: Option<String>,
    pub title: Option<String>,
    pub quote_text: String,
    pub theme: String,
    pub mood: String,
    pub style: String,
    pub custom_prompt: Option<String>,
    pub generation_mode: GenerationMode,
    pub aspect_ratio: String,
    pub duration: u32,
    pub resolution: String,
    pub fps: u32,
    pub motion_effect: MotionEffect,
    pub match_mode: String,
    pub source_image_path: Option<String>,
    pub stock_provider: Option<String>,
    pub stock_video_url: Option<String>,
    pub ai_video_provider: Option<String>,
    pub enhancement: EnhancementOptions,
}

impl Default for GenerateBackgroundRequest {
    fn default() -> Self {
        Self {
            quote_project_id: None,
            title: None,
            quote_text: String::new(),
            theme: "Auto".into(),
            mood: "Inspirational".into(),
            style: "Motivational".into(),
            custom_prompt: None,
            generation_mode: GenerationMode::Hybrid,
            aspect_ratio: "9:16".into(),
            duration: 15,
            resolution: "1080p".into(),
            fps: 30,
            motion_effect: MotionEffect::SlowZoomIn,
            match_mode: "auto".into(),
            source_image_path: None,
            stock_provider: None,
            stock_video_url: None,
            ai_video_provider: None,
            enhancement: EnhancementOptions::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockSearchResult {
    pub id: String,
    pub provider: String,
    pub title: String,
    pub preview_image_url: String,
    pub video_url: String,
    pub width: u32,
    pub height: u32,
    pub duration_s: f64,
    pub author: String,
    pub license: String,
    pub attribution: String,
    pub source_page_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundProjectBundle {
    pub project: BackgroundProject,
    pub scenes: Vec<BackgroundScene>,
    pub assets: Vec<BackgroundAsset>,
    pub jobs: Vec<BackgroundGenerationJob>,
    pub idea: Option<BackgroundIdea>,
    pub prompt_bundle: Option<PromptBundle>,
}
