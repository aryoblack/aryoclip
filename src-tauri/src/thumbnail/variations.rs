//! Distinct Thumbnail Variations Builder.
//!
//! Produces 3 genuinely different structural compositions (NOT mere color swaps):
//! - **A. Cinematic Professional**: Rule-of-thirds subject placement, anamorphic depth-of-field blur,
//!   directional key/rim spotlight, refined two-tone editorial typography in clean negative space.
//! - **B. Bold Viral Style**: Tighter expressive subject zoom, asymmetric opposite-third framing,
//!   oversized slightly tilted impact typography with thick outline, energetic callout badge & arrow/slash accents.
//! - **C. Minimalist Premium**: Airy luxury negative space, subtle matte contrast grade, crisp geometric
//!   vertical/horizontal rule accent, balanced smaller clean typography with ultra-high legibility.

use crate::thumbnail::models::{
    AiConcept, AiThumbnailAnalysis, CandidateFrame, ClipContext, DesignConfig, NicheId, ShapeLayer,
    SubjectSide, TextAlign, TextLayer, VariationType,
};
use crate::thumbnail::presets::get_preset;

fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a.max(1)
}

/// Resolves thumbnail canvas dimensions `(width, height, aspect_ratio)` matching the source video.
pub fn resolve_canvas_dimensions(video_w: u32, video_h: u32, format: &str) -> (u32, u32, String) {
    if video_w == 0 || video_h == 0 {
        return if format.to_ascii_lowercase().contains("916") {
            (1080, 1920, "9:16".into())
        } else {
            (1280, 720, "16:9".into())
        };
    }

    let ratio = video_w as f64 / video_h as f64;
    if (ratio - 16.0 / 9.0).abs() < 0.04 {
        (1280, 720, "16:9".into())
    } else if (ratio - 9.0 / 16.0).abs() < 0.04 {
        (1080, 1920, "9:16".into())
    } else if (ratio - 1.0).abs() < 0.04 {
        (1080, 1080, "1:1".into())
    } else if (ratio - 4.0 / 5.0).abs() < 0.04 {
        (1080, 1350, "4:5".into())
    } else if (ratio - 4.0 / 3.0).abs() < 0.04 {
        (1280, 960, "4:3".into())
    } else if (ratio - 3.0 / 4.0).abs() < 0.04 {
        (1080, 1440, "3:4".into())
    } else {
        let (w, h) = if video_w >= video_h {
            let w = 1280u32;
            let h = (((w as f64 / ratio).round() as u32) / 2 * 2).max(2);
            (w, h)
        } else {
            let w = 1080u32;
            let h = (((w as f64 / ratio).round() as u32) / 2 * 2).max(2);
            (w, h)
        };
        let g = gcd_u32(w, h);
        let rw = w / g;
        let rh = h / g;
        let label = if rw <= 32 && rh <= 32 {
            format!("{rw}:{rh}")
        } else {
            format!("{:.2}:1", w as f64 / h as f64)
        };
        (w, h, label)
    }
}

pub fn build_variation_design(
    niche: NicheId,
    variation_type: VariationType,
    analysis: &AiThumbnailAnalysis,
    concept: &AiConcept,
    frame: &CandidateFrame,
    clip_ctx: Option<&ClipContext>,
    image_path_override: Option<&str>,
    image_source: &str,
    provider_note: &str,
) -> DesignConfig {
    let preset = get_preset(niche);
    let mut cfg = preset.default_design.clone();
    if let Some(ctx) = clip_ctx {
        let (cw, ch, ar) = resolve_canvas_dimensions(ctx.source_width, ctx.source_height, &ctx.format);
        cfg.canvas_width = cw;
        cfg.canvas_height = ch;
        cfg.aspect_ratio = ar;
    }
    cfg.niche = niche;
    cfg.variation_type = variation_type;
    cfg.background_mode = if image_source == "ai_generated" || image_source == "ai_edited_frame" {
        "ai_generated".into()
    } else {
        "video_frame".into()
    };
    cfg.background_image_path = image_path_override
        .map(|s| s.to_string())
        .unwrap_or_else(|| frame.image_path.clone());
    cfg.frame_timestamp_s = frame.timestamp_s;
    cfg.image_source = image_source.to_string();
    cfg.image_provider_note = provider_note.to_string();
    cfg.ai_headlines = analysis.headline_alternatives.clone();
    cfg.visual_concept = concept.visual_hook_idea.clone();

    // Anchor focal coordinates from actual analyzed frame
    cfg.composition.focal_x = frame.focal_x;
    cfg.composition.focal_y = frame.focal_y;

    let headline_text = if concept.headline.trim().is_empty() {
        analysis
            .headline_alternatives
            .first()
            .cloned()
            .unwrap_or_else(|| "MOMEN TERBAIK!".into())
    } else {
        concept.headline.clone()
    };

    match variation_type {
        VariationType::CinematicProfessional => {
            apply_cinematic_layout(&mut cfg, &preset.summary.default_font, &headline_text, &concept.kicker_badge);
        }
        VariationType::BoldViralStyle => {
            apply_bold_viral_layout(&mut cfg, &preset.summary.default_font, &headline_text, &concept.kicker_badge);
        }
        VariationType::MinimalistPremium => {
            apply_minimalist_premium_layout(&mut cfg, &preset.summary.default_font, &headline_text, &concept.kicker_badge);
        }
    }

    if cfg.canvas_height > cfg.canvas_width {
        adapt_layout_for_portrait(&mut cfg);
    }

    cfg
}

fn adapt_layout_for_portrait(cfg: &mut DesignConfig) {
    cfg.composition.subject_side = SubjectSide::CenterFocus;
    cfg.composition.scrim_direction = "bottom".into();
    cfg.composition.negative_space_scrim = cfg.composition.negative_space_scrim.max(0.84);

    for shape in &mut cfg.shape_layers {
        match shape.id.as_str() {
            "cin-accent-rule" => {
                shape.x = 0.38;
                shape.y = 0.56;
                shape.width = 0.24;
                shape.height = 0.006;
            }
            "viral-slash" | "min-vertical-bar" => {
                shape.opacity = 0.0;
            }
            "viral-arrow" => {
                shape.x = 0.45;
                shape.y = 0.51;
                shape.rotation_deg = 90.0;
            }
            _ => {}
        }
    }

    for tl in &mut cfg.text_layers {
        match tl.role.as_str() {
            "kicker" | "badge" => {
                tl.x = 0.08;
                tl.y = 0.57;
                tl.max_width = 0.84;
                tl.align = TextAlign::Center;
            }
            "headline" => {
                tl.x = 0.08;
                tl.y = 0.63;
                tl.max_width = 0.84;
                tl.align = TextAlign::Center;
                tl.font_size = (tl.font_size * 0.92).max(56.0);
            }
            _ => {
                tl.x = 0.08;
                tl.max_width = 0.84;
                tl.align = TextAlign::Center;
            }
        }
    }
}

fn apply_cinematic_layout(
    cfg: &mut DesignConfig,
    default_font: &str,
    headline: &str,
    kicker: &str,
) {
    // Subject positioned cleanly on right third; deep atmospheric negative space on left
    cfg.composition.rule_of_thirds = true;
    cfg.composition.subject_side = SubjectSide::RightThird;
    cfg.composition.subject_scale = 1.10;
    cfg.composition.negative_space_scrim = 0.84;
    cfg.composition.scrim_direction = "left".into();
    cfg.composition.depth_of_field_blur = 8.5;
    cfg.composition.subject_focus_radius = 0.37;
    cfg.composition.dynamic_framing = false;
    cfg.composition.border_px = 0;

    cfg.enhancement.contrast = (cfg.enhancement.contrast * 1.04).clamp(1.12, 1.38);
    cfg.enhancement.cinematic_lighting = 0.68;
    cfg.enhancement.vignette = 0.48;
    cfg.enhancement.color_grading = 0.52;
    cfg.enhancement.subject_isolation = 0.58;

    cfg.shape_layers = vec![
        ShapeLayer {
            id: "cin-glow".into(),
            shape_type: "glow_orb".into(),
            x: 0.56,
            y: 0.16,
            width: 0.38,
            height: 0.62,
            color: cfg.palette.accent_highlight.clone(),
            secondary_color: cfg.palette.secondary_accent.clone(),
            opacity: 0.24,
            z_index: 8,
            ..Default::default()
        },
        ShapeLayer {
            id: "cin-accent-rule".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.29,
            width: 0.11,
            height: 0.011,
            color: cfg.palette.accent_highlight.clone(),
            secondary_color: cfg.palette.secondary_accent.clone(),
            opacity: 0.95,
            z_index: 20,
            ..Default::default()
        },
    ];

    let mut texts = Vec::new();
    if !kicker.trim().is_empty() {
        texts.push(TextLayer {
            id: "kicker-cinematic".into(),
            role: "kicker".into(),
            text: kicker.to_uppercase(),
            font_family: "Poppins-SemiBold".into(),
            font_size: 26.0,
            x: 0.06,
            y: 0.22,
            max_width: 0.42,
            align: TextAlign::Left,
            color: cfg.palette.accent_highlight.clone(),
            highlight_color: cfg.palette.accent_highlight.clone(),
            highlight_last_line: false,
            gradient_fill: false,
            stroke_width: 4.0,
            stroke_color: cfg.palette.stroke_color.clone(),
            letter_spacing: 2.5,
            z_index: 31,
            ..Default::default()
        });
    }
    texts.push(TextLayer {
        id: "headline-main".into(),
        role: "headline".into(),
        text: headline.to_string(),
        font_family: default_font.to_string(),
        font_size: 96.0,
        auto_fit: true,
        x: 0.06,
        y: 0.33,
        max_width: 0.50,
        align: TextAlign::Left,
        color: cfg.palette.primary_text.clone(),
        highlight_color: cfg.palette.accent_highlight.clone(),
        highlight_last_line: true,
        gradient_fill: true,
        stroke_width: 7.5,
        stroke_color: cfg.palette.stroke_color.clone(),
        shadow_opacity: 0.88,
        shadow_offset_x: 5.0,
        shadow_offset_y: 8.0,
        shadow_blur: 12.0,
        line_height: 1.06,
        z_index: 30,
        ..Default::default()
    });
    cfg.text_layers = texts;
}

fn apply_bold_viral_layout(
    cfg: &mut DesignConfig,
    _default_font: &str,
    headline: &str,
    kicker: &str,
) {
    // Tighter expressive crop on LeftThird; massive high-energy viral stack on Right side (above YouTube duration safe zone!)
    cfg.composition.rule_of_thirds = true;
    cfg.composition.subject_side = SubjectSide::LeftThird;
    cfg.composition.subject_scale = 1.24;
    cfg.composition.negative_space_scrim = 0.78;
    cfg.composition.scrim_direction = "right".into();
    cfg.composition.depth_of_field_blur = 5.5;
    cfg.composition.subject_focus_radius = 0.36;
    cfg.composition.dynamic_framing = true;
    cfg.composition.border_px = 8;

    cfg.enhancement.sharpen = (cfg.enhancement.sharpen + 0.25).clamp(0.75, 1.30);
    cfg.enhancement.saturation = (cfg.enhancement.saturation * 1.15).clamp(1.18, 1.55);
    cfg.enhancement.contrast = (cfg.enhancement.contrast * 1.08).clamp(1.18, 1.42);
    cfg.enhancement.subject_isolation = 0.72;
    cfg.enhancement.vignette = 0.34;

    cfg.shape_layers = vec![
        ShapeLayer {
            id: "viral-slash".into(),
            shape_type: "diagonal_slash".into(),
            x: 0.43,
            y: 0.0,
            width: 0.045,
            height: 1.0,
            color: cfg.palette.accent_highlight.clone(),
            secondary_color: cfg.palette.badge_bg.clone(),
            opacity: 0.52,
            rotation_deg: -10.0,
            z_index: 12,
            ..Default::default()
        },
        ShapeLayer {
            id: "viral-arrow".into(),
            shape_type: "arrow".into(),
            x: 0.38,
            y: 0.20,
            width: 0.095,
            height: 0.095,
            color: cfg.palette.badge_bg.clone(),
            secondary_color: cfg.palette.accent_highlight.clone(),
            opacity: 0.96,
            rotation_deg: -16.0,
            z_index: 26,
            ..Default::default()
        },
    ];

    let badge_label = if kicker.trim().is_empty() {
        "WAJIB TAHU!".to_string()
    } else {
        kicker.to_uppercase()
    };

    cfg.text_layers = vec![
        TextLayer {
            id: "badge-viral".into(),
            role: "badge".into(),
            text: badge_label,
            font_family: "ArchivoBlack".into(),
            font_size: 29.0,
            x: 0.47,
            y: 0.16,
            max_width: 0.44,
            align: TextAlign::Left,
            color: cfg.palette.badge_text.clone(),
            highlight_color: cfg.palette.badge_text.clone(),
            highlight_last_line: false,
            gradient_fill: false,
            stroke_width: 0.0,
            background_box: true,
            background_color: cfg.palette.badge_bg.clone(),
            background_opacity: 0.96,
            background_padding: 12.0,
            rotation_deg: -2.0,
            z_index: 32,
            ..Default::default()
        },
        TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: headline.to_string(),
            font_family: "Anton".into(),
            font_size: 108.0,
            auto_fit: true,
            x: 0.47,
            y: 0.29,
            max_width: 0.47,
            align: TextAlign::Left,
            color: "#FFFFFF".into(),
            highlight_color: cfg.palette.accent_highlight.clone(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 10.0,
            stroke_color: "#05070C".into(),
            shadow_opacity: 0.92,
            shadow_offset_x: 6.0,
            shadow_offset_y: 9.0,
            shadow_blur: 12.0,
            line_height: 1.03,
            rotation_deg: -1.5,
            z_index: 30,
            ..Default::default()
        },
    ];
}

fn apply_minimalist_premium_layout(
    cfg: &mut DesignConfig,
    _default_font: &str,
    headline: &str,
    kicker: &str,
) {
    // Generous clean negative space, refined geometric vertical accent bar, ultra-clean Poppins ExtraBold
    cfg.composition.rule_of_thirds = true;
    cfg.composition.subject_side = SubjectSide::RightThird;
    cfg.composition.subject_scale = 1.04;
    cfg.composition.negative_space_scrim = 0.86;
    cfg.composition.scrim_direction = "left".into();
    cfg.composition.depth_of_field_blur = 7.0;
    cfg.composition.subject_focus_radius = 0.40;
    cfg.composition.dynamic_framing = false;
    cfg.composition.border_px = 0;

    cfg.enhancement.sharpen = 0.58;
    cfg.enhancement.saturation = (cfg.enhancement.saturation * 0.94).clamp(0.90, 1.22);
    cfg.enhancement.contrast = 1.16;
    cfg.enhancement.cinematic_lighting = 0.45;
    cfg.enhancement.vignette = 0.36;

    cfg.shape_layers = vec![
        ShapeLayer {
            id: "min-vertical-bar".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.28,
            width: 0.008,
            height: 0.38,
            color: cfg.palette.accent_highlight.clone(),
            secondary_color: cfg.palette.secondary_accent.clone(),
            opacity: 0.95,
            z_index: 20,
            ..Default::default()
        },
        ShapeLayer {
            id: "min-corner-frame".into(),
            shape_type: "corner_frame".into(),
            x: 0.035,
            y: 0.05,
            width: 0.93,
            height: 0.90,
            color: "#FFFFFF".into(),
            secondary_color: cfg.palette.accent_highlight.clone(),
            opacity: 0.22,
            stroke_width: 2.0,
            z_index: 15,
            ..Default::default()
        },
    ];

    let mut texts = Vec::new();
    if !kicker.trim().is_empty() {
        texts.push(TextLayer {
            id: "min-kicker".into(),
            role: "kicker".into(),
            text: kicker.to_uppercase(),
            font_family: "Poppins-SemiBold".into(),
            font_size: 22.0,
            x: 0.085,
            y: 0.28,
            max_width: 0.40,
            align: TextAlign::Left,
            color: "#CBD5E1".into(),
            highlight_color: "#CBD5E1".into(),
            highlight_last_line: false,
            gradient_fill: false,
            stroke_width: 3.0,
            stroke_color: cfg.palette.stroke_color.clone(),
            letter_spacing: 3.0,
            z_index: 31,
            ..Default::default()
        });
    }
    texts.push(TextLayer {
        id: "headline-main".into(),
        role: "headline".into(),
        text: headline.to_string(),
        font_family: "Poppins-ExtraBold".into(),
        font_size: 80.0,
        auto_fit: true,
        x: 0.085,
        y: 0.35,
        max_width: 0.46,
        align: TextAlign::Left,
        color: "#F8FAFC".into(),
        highlight_color: cfg.palette.accent_highlight.clone(),
        highlight_last_line: true,
        gradient_fill: false,
        stroke_width: 5.5,
        stroke_color: cfg.palette.stroke_color.clone(),
        shadow_opacity: 0.78,
        shadow_offset_x: 4.0,
        shadow_offset_y: 6.0,
        shadow_blur: 10.0,
        line_height: 1.10,
        z_index: 30,
        ..Default::default()
    });
    cfg.text_layers = texts;
}
