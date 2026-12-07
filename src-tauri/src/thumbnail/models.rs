//! Data models and design configuration contracts for the AI Thumbnail Generator.

use serde::{Deserialize, Serialize};

/// Supported creator niches (12 distinct presets, never sharing one generic template).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NicheId {
    Gaming,
    Podcast,
    Motivation,
    Business,
    Education,
    News,
    Entertainment,
    Technology,
    Reaction,
    Documentary,
    Lifestyle,
    Custom,
}

impl NicheId {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Gaming => "gaming",
            Self::Podcast => "podcast",
            Self::Motivation => "motivation",
            Self::Business => "business",
            Self::Education => "education",
            Self::News => "news",
            Self::Entertainment => "entertainment",
            Self::Technology => "technology",
            Self::Reaction => "reaction",
            Self::Documentary => "documentary",
            Self::Lifestyle => "lifestyle",
            Self::Custom => "custom",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gaming" => Self::Gaming,
            "podcast" => Self::Podcast,
            "motivation" | "motivasi" => Self::Motivation,
            "business" | "bisnis" | "finance" => Self::Business,
            "education" | "edukasi" => Self::Education,
            "news" | "berita" => Self::News,
            "entertainment" | "hiburan" => Self::Entertainment,
            "technology" | "teknologi" | "tech" => Self::Technology,
            "reaction" | "reaksi" => Self::Reaction,
            "documentary" | "dokumenter" => Self::Documentary,
            "lifestyle" | "gaya_hidup" => Self::Lifestyle,
            _ => Self::Custom,
        }
    }

    pub fn all() -> &'static [NicheId] {
        &[
            Self::Gaming,
            Self::Podcast,
            Self::Motivation,
            Self::Business,
            Self::Education,
            Self::News,
            Self::Entertainment,
            Self::Technology,
            Self::Reaction,
            Self::Documentary,
            Self::Lifestyle,
            Self::Custom,
        ]
    }
}

/// Three distinct design philosophies generated per run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariationType {
    CinematicProfessional,
    BoldViralStyle,
    MinimalistPremium,
}

impl VariationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CinematicProfessional => "cinematic_professional",
            Self::BoldViralStyle => "bold_viral_style",
            Self::MinimalistPremium => "minimalist_premium",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::CinematicProfessional => "A. Cinematic Professional",
            Self::BoldViralStyle => "B. Bold Viral Style",
            Self::MinimalistPremium => "C. Minimalist Premium",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cinematic_professional" | "cinematic" | "a" => Self::CinematicProfessional,
            "bold_viral_style" | "bold_viral" | "viral" | "b" => Self::BoldViralStyle,
            "minimalist_premium" | "minimalist" | "c" => Self::MinimalistPremium,
            _ => Self::CinematicProfessional,
        }
    }

    pub fn all() -> &'static [VariationType] {
        &[
            Self::CinematicProfessional,
            Self::BoldViralStyle,
            Self::MinimalistPremium,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectSide {
    LeftThird,
    RightThird,
    CenterFocus,
    SplitFrame,
}

impl Default for SubjectSide {
    fn default() -> Self {
        Self::RightThird
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl Default for TextAlign {
    fn default() -> Self {
        Self::Left
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorPalette {
    pub primary_text: String,
    pub accent_highlight: String,
    pub secondary_accent: String,
    pub background_tint: String,
    pub stroke_color: String,
    pub shadow_color: String,
    pub badge_bg: String,
    pub badge_text: String,
}

impl Default for ColorPalette {
    fn default() -> Self {
        Self {
            primary_text: "#FFFFFF".into(),
            accent_highlight: "#FFD60A".into(),
            secondary_accent: "#14B8A6".into(),
            background_tint: "#0B1320".into(),
            stroke_color: "#07090E".into(),
            shadow_color: "#000000".into(),
            badge_bg: "#EF4444".into(),
            badge_text: "#FFFFFF".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CompositionConfig {
    pub rule_of_thirds: bool,
    pub subject_side: SubjectSide,
    /// Subject focal center normalized [0..1, 0..1] in source frame.
    pub focal_x: f32,
    pub focal_y: f32,
    /// Subject zoom / crop factor (1.0 = full frame, >1.0 = tighter crop around subject).
    pub subject_scale: f32,
    /// Pan offset of background/subject on canvas [-0.5..0.5].
    pub pan_x: f32,
    pub pan_y: f32,
    /// Negative space directional scrim strength [0..1].
    pub negative_space_scrim: f32,
    /// Scrim direction: "left", "right", "bottom", "radial".
    pub scrim_direction: String,
    /// Depth of field background blur radius (0 = off, up to 24).
    pub depth_of_field_blur: f32,
    /// Radius around focal point protected from blur [0.15..0.65].
    pub subject_focus_radius: f32,
    /// Dynamic diagonal / framing lines enabled.
    pub dynamic_framing: bool,
    /// Optional border frame thickness in px at 1280x720 reference (0 = none).
    pub border_px: u32,
}

impl Default for CompositionConfig {
    fn default() -> Self {
        Self {
            rule_of_thirds: true,
            subject_side: SubjectSide::RightThird,
            focal_x: 0.58,
            focal_y: 0.42,
            subject_scale: 1.08,
            pan_x: 0.0,
            pan_y: 0.0,
            negative_space_scrim: 0.78,
            scrim_direction: "left".into(),
            depth_of_field_blur: 6.0,
            subject_focus_radius: 0.36,
            dynamic_framing: true,
            border_px: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageEnhancementConfig {
    /// Sharpening strength [0.0..2.0].
    pub sharpen: f32,
    /// Contrast multiplier [0.6..1.8], 1.0 = neutral.
    pub contrast: f32,
    /// Brightness offset [-0.3..0.3], 0.0 = neutral.
    pub brightness: f32,
    /// Saturation multiplier [0.0..2.0], 1.0 = neutral.
    pub saturation: f32,
    /// Color temperature / warmth shift [-1.0 cool .. 1.0 warm].
    pub warmth: f32,
    /// Cinematic rim / key spotlight intensity [0.0..1.0].
    pub cinematic_lighting: f32,
    /// Subject local clarity & pop [0.0..1.0].
    pub subject_isolation: f32,
    /// Optical edge vignette [0.0..1.0].
    pub vignette: f32,
    /// Color grading split-tone strength [0.0..1.0].
    pub color_grading: f32,
    /// Auto white-balance / levels correction.
    pub auto_color_correct: bool,
}

impl Default for ImageEnhancementConfig {
    fn default() -> Self {
        Self {
            sharpen: 0.65,
            contrast: 1.16,
            brightness: 0.02,
            saturation: 1.20,
            warmth: 0.05,
            cinematic_lighting: 0.45,
            subject_isolation: 0.50,
            vignette: 0.35,
            color_grading: 0.35,
            auto_color_correct: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TextLayer {
    pub id: String,
    pub role: String, // "headline" | "kicker" | "badge" | "custom"
    pub text: String,
    pub font_family: String,
    /// Reference font size on a 1280x720 canvas.
    pub font_size: f32,
    pub auto_fit: bool,
    /// Normalized anchor position [0..1] on canvas.
    pub x: f32,
    pub y: f32,
    /// Normalized max width [0.15..0.95] before wrapping.
    pub max_width: f32,
    pub align: TextAlign,
    pub color: String,
    pub highlight_color: String,
    /// Words (1-based index or keyword) or last-line emphasis using `highlight_color` / gradient.
    pub highlight_last_line: bool,
    pub gradient_fill: bool,
    pub stroke_width: f32,
    pub stroke_color: String,
    pub shadow_opacity: f32,
    pub shadow_offset_x: f32,
    pub shadow_offset_y: f32,
    pub shadow_blur: f32,
    /// Optional pill/gradient box behind text.
    pub background_box: bool,
    pub background_color: String,
    pub background_opacity: f32,
    pub background_padding: f32,
    pub uppercase: bool,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub rotation_deg: f32,
    pub visible: bool,
    pub locked: bool,
    pub z_index: i32,
}

impl Default for TextLayer {
    fn default() -> Self {
        Self {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "RAHASIA PRO!".into(),
            font_family: "Anton".into(),
            font_size: 98.0,
            auto_fit: true,
            x: 0.06,
            y: 0.34,
            max_width: 0.52,
            align: TextAlign::Left,
            color: "#FFFFFF".into(),
            highlight_color: "#FFD60A".into(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 8.0,
            stroke_color: "#07090E".into(),
            shadow_opacity: 0.82,
            shadow_offset_x: 5.0,
            shadow_offset_y: 7.0,
            shadow_blur: 10.0,
            background_box: false,
            background_color: "#090D16".into(),
            background_opacity: 0.78,
            background_padding: 16.0,
            uppercase: true,
            line_height: 1.06,
            letter_spacing: 1.0,
            rotation_deg: 0.0,
            visible: true,
            locked: false,
            z_index: 30,
        }
    }
}

/// Vector/procedural shapes and decorative studio accents.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeLayer {
    pub id: String,
    /// "accent_bar" | "rect" | "pill" | "circle" | "glow_orb" | "arrow" | "corner_frame" | "diagonal_slash"
    pub shape_type: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: String,
    pub secondary_color: String,
    pub opacity: f32,
    pub stroke_width: f32,
    pub rotation_deg: f32,
    pub visible: bool,
    pub locked: bool,
    pub z_index: i32,
}

impl Default for ShapeLayer {
    fn default() -> Self {
        Self {
            id: "accent-bar-1".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.29,
            width: 0.14,
            height: 0.012,
            color: "#FFD60A".into(),
            secondary_color: "#F59E0B".into(),
            opacity: 0.95,
            stroke_width: 0.0,
            rotation_deg: 0.0,
            visible: true,
            locked: false,
            z_index: 20,
        }
    }
}

/// Custom uploaded subject cutout, logo, sticker, or replacement image layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageLayer {
    pub id: String,
    /// "subject" | "overlay" | "logo"
    pub role: String,
    pub image_path: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Normalized source crop [x, y, w, h] within [0..1].
    pub crop_x: f32,
    pub crop_y: f32,
    pub crop_w: f32,
    pub crop_h: f32,
    pub opacity: f32,
    pub border_radius: f32,
    pub shadow_opacity: f32,
    pub rim_glow_color: String,
    pub rim_glow_intensity: f32,
    pub visible: bool,
    pub locked: bool,
    pub z_index: i32,
}

impl Default for ImageLayer {
    fn default() -> Self {
        Self {
            id: "img-layer-1".into(),
            role: "subject".into(),
            image_path: String::new(),
            x: 0.56,
            y: 0.08,
            width: 0.40,
            height: 0.88,
            crop_x: 0.0,
            crop_y: 0.0,
            crop_w: 1.0,
            crop_h: 1.0,
            opacity: 1.0,
            border_radius: 0.0,
            shadow_opacity: 0.55,
            rim_glow_color: "#14B8A6".into(),
            rim_glow_intensity: 0.35,
            visible: true,
            locked: false,
            z_index: 15,
        }
    }
}

/// Complete serializable, editable thumbnail scene graph stored in `design_config`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignConfig {
    pub schema_version: u32,
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub aspect_ratio: String,
    pub niche: NicheId,
    pub variation_type: VariationType,
    /// Source of base canvas background: "video_frame" | "custom_image" | "ai_generated" | "solid_gradient"
    pub background_mode: String,
    pub background_image_path: String,
    pub frame_timestamp_s: f64,
    /// Provenance transparency: "video_frame_enhanced" | "ai_generated" | "ai_edited_frame" | "custom_upload"
    pub image_source: String,
    pub image_provider_note: String,
    pub palette: ColorPalette,
    pub composition: CompositionConfig,
    pub enhancement: ImageEnhancementConfig,
    pub image_layers: Vec<ImageLayer>,
    pub shape_layers: Vec<ShapeLayer>,
    pub text_layers: Vec<TextLayer>,
    pub ai_headlines: Vec<String>,
    pub visual_concept: String,
    pub quality_report: Option<QualityReport>,
}

impl Default for DesignConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            canvas_width: 1280,
            canvas_height: 720,
            aspect_ratio: "16:9".into(),
            niche: NicheId::Podcast,
            variation_type: VariationType::CinematicProfessional,
            background_mode: "video_frame".into(),
            background_image_path: String::new(),
            frame_timestamp_s: 0.0,
            image_source: "video_frame_enhanced".into(),
            image_provider_note: String::new(),
            palette: ColorPalette::default(),
            composition: CompositionConfig::default(),
            enhancement: ImageEnhancementConfig::default(),
            image_layers: Vec::new(),
            shape_layers: vec![ShapeLayer::default()],
            text_layers: vec![TextLayer::default()],
            ai_headlines: Vec::new(),
            visual_concept: String::new(),
            quality_report: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSummary {
    pub id: NicheId,
    pub name: String,
    pub description: String,
    pub headline_strategy: String,
    pub recommended_layout: String,
    pub default_font: String,
    pub palette: ColorPalette,
    pub composition: CompositionConfig,
    pub enhancement: ImageEnhancementConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateFrame {
    pub index: usize,
    pub timestamp_s: f64,
    pub image_path: String,
    pub image_data_url: Option<String>,
    pub sharpness_score: f32,
    pub brightness_score: f32,
    pub contrast_score: f32,
    pub face_present: bool,
    pub focal_x: f32,
    pub focal_y: f32,
    pub total_score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipContext {
    pub clip_id: String,
    pub session_id: String,
    pub rank: i64,
    pub hook_title: String,
    pub session_title: String,
    pub reason: String,
    pub social_caption: String,
    pub transcript_excerpt: String,
    pub start_s: f64,
    pub end_s: f64,
    pub peak_s: Option<f64>,
    pub duration_s: f64,
    pub source_width: u32,
    pub source_height: u32,
    pub format: String,
    pub video_path: String,
    pub existing_thumb_path: Option<String>,
    pub detected_focal_points: Vec<(f64, f32, f32, f32)>, // (t, cx, cy, w)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConcept {
    pub variation_type: VariationType,
    pub headline: String,
    pub kicker_badge: String,
    pub visual_hook_idea: String,
    pub subject_side: SubjectSide,
    pub mood_lighting: String,
    pub ai_image_prompt: String,
    pub recommended_frame_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiThumbnailAnalysis {
    pub detected_niche: NicheId,
    pub core_hook_summary: String,
    pub target_emotion: String,
    pub focal_subject_description: String,
    pub headline_alternatives: Vec<String>,
    pub concepts: Vec<AiConcept>,
    /// "llm" | "heuristic_fallback"
    pub ai_mode: String,
    pub provider_used: String,
    pub model_used: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityCheckItem {
    pub key: String,
    pub label: String,
    /// "pass" | "warn" | "fail"
    pub status: String,
    pub score: u32,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityReport {
    /// Design quality indicator [0..100], NOT a CTR guarantee.
    pub overall_score: u32,
    pub grade: String,
    pub small_preview_readable: bool,
    pub contrast_ratio: f32,
    pub checks: Vec<QualityCheckItem>,
    pub warnings: Vec<String>,
    pub disclaimer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailProject {
    pub id: String,
    pub video_id: String,
    pub title: String,
    pub niche: String,
    pub status: String,
    pub metadata_json: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailVariation {
    pub id: String,
    pub project_id: String,
    pub variation_type: String,
    pub image_path: String,
    pub image_data_url: Option<String>,
    pub design_config: DesignConfig,
    pub ai_prompt: String,
    pub is_selected: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailProjectBundle {
    pub project: ThumbnailProject,
    pub clip_context: Option<ClipContext>,
    pub variations: Vec<ThumbnailVariation>,
    pub assets: Vec<ThumbnailAsset>,
    pub candidate_frames: Vec<CandidateFrame>,
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailTemplate {
    pub id: String,
    pub name: String,
    pub niche: String,
    pub template_config: DesignConfig,
    pub preview_path: String,
    pub is_active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailAsset {
    pub id: String,
    pub project_id: String,
    pub asset_type: String,
    pub asset_path: String,
    pub asset_data_url: Option<String>,
    pub metadata: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerateThumbnailRequest {
    pub video_id: String,
    pub project_id: Option<String>,
    pub niche: Option<String>,
    pub custom_headline_hint: Option<String>,
    /// If set, regenerates specifically based on this variation type.
    pub target_variation: Option<String>,
    pub use_ai_image_provider: bool,
    pub force_regenerate: bool,
}

impl Default for GenerateThumbnailRequest {
    fn default() -> Self {
        Self {
            video_id: String::new(),
            project_id: None,
            niche: None,
            custom_headline_hint: None,
            target_variation: None,
            use_ai_image_provider: false,
            force_regenerate: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerationProgress {
    pub job_id: String,
    pub video_id: String,
    /// "idle" | "running" | "completed" | "cancelled" | "failed"
    pub status: String,
    pub percent: u8,
    pub stage: String,
    pub detail: String,
    pub project_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportOptions {
    pub variation_id: String,
    /// Default 1280x720 (YouTube 16:9 HD). Also supports 1920x1080, 1080x1920, 1080x1080, etc.
    pub width: u32,
    pub height: u32,
    /// "jpg" | "png"
    pub format: String,
    /// JPEG quality [70..100], default 95.
    pub quality: u8,
    pub destination_path: Option<String>,
    pub attach_to_clip: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            variation_id: String::new(),
            width: 1280,
            height: 720,
            format: "jpg".into(),
            quality: 95,
            destination_path: None,
            attach_to_clip: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub output_path: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub size_bytes: u64,
    pub attached_to_clip: bool,
    pub quality_report: QualityReport,
}
