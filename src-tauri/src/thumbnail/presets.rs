//! 12 Distinct Niche Presets for AryoClip Professional AI Thumbnail Generator.
//!
//! Every niche defines its own bespoke color palette, typography font & sizing,
//! composition layout, image enhancement curve, decorative elements, and headline strategy.

use crate::thumbnail::models::{
    ColorPalette, CompositionConfig, DesignConfig, ImageEnhancementConfig, NicheId, PresetSummary,
    ShapeLayer, SubjectSide, TextAlign, TextLayer, VariationType,
};

pub struct NichePresetBundle {
    pub summary: PresetSummary,
    pub default_design: DesignConfig,
}

pub fn get_preset(niche: NicheId) -> NichePresetBundle {
    match niche {
        NicheId::Gaming => build_gaming(),
        NicheId::Podcast => build_podcast(),
        NicheId::Motivation => build_motivation(),
        NicheId::Business => build_business(),
        NicheId::Education => build_education(),
        NicheId::News => build_news(),
        NicheId::Entertainment => build_entertainment(),
        NicheId::Technology => build_technology(),
        NicheId::Reaction => build_reaction(),
        NicheId::Documentary => build_documentary(),
        NicheId::Lifestyle => build_lifestyle(),
        NicheId::Custom => build_custom(),
    }
}

pub fn all_presets() -> Vec<NichePresetBundle> {
    NicheId::all().iter().copied().map(get_preset).collect()
}

pub fn list_preset_summaries() -> Vec<PresetSummary> {
    all_presets().into_iter().map(|b| b.summary).collect()
}

fn build_gaming() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#00F5D4".into(),
        secondary_accent: "#FF2A85".into(),
        background_tint: "#0D0628".into(),
        stroke_color: "#050214".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#FF2A85".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.65,
        focal_y: 0.40,
        subject_scale: 1.18,
        pan_x: 0.04,
        pan_y: 0.0,
        negative_space_scrim: 0.72,
        scrim_direction: "left".into(),
        depth_of_field_blur: 5.0,
        subject_focus_radius: 0.38,
        dynamic_framing: true,
        border_px: 8,
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.95,
        contrast: 1.26,
        brightness: 0.03,
        saturation: 1.38,
        warmth: -0.08,
        cinematic_lighting: 0.65,
        subject_isolation: 0.68,
        vignette: 0.42,
        color_grading: 0.55,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Gaming,
        variation_type: VariationType::BoldViralStyle,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![
            ShapeLayer {
                id: "gaming-slash".into(),
                shape_type: "diagonal_slash".into(),
                x: 0.46,
                y: 0.0,
                width: 0.05,
                height: 1.0,
                color: "#00F5D4".into(),
                secondary_color: "#FF2A85".into(),
                opacity: 0.55,
                rotation_deg: -12.0,
                z_index: 12,
                ..Default::default()
            },
            ShapeLayer {
                id: "gaming-glow".into(),
                shape_type: "glow_orb".into(),
                x: 0.62,
                y: 0.25,
                width: 0.32,
                height: 0.48,
                color: "#FF2A85".into(),
                secondary_color: "#00F5D4".into(),
                opacity: 0.38,
                z_index: 8,
                ..Default::default()
            },
        ],
        text_layers: vec![
            TextLayer {
                id: "kicker-badge".into(),
                role: "badge".into(),
                text: "PRO META".into(),
                font_family: "ArchivoBlack".into(),
                font_size: 30.0,
                x: 0.05,
                y: 0.16,
                max_width: 0.32,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#FFFFFF".into(),
                highlight_last_line: false,
                gradient_fill: false,
                stroke_width: 0.0,
                background_box: true,
                background_color: "#FF2A85".into(),
                background_opacity: 0.95,
                background_padding: 12.0,
                rotation_deg: -2.0,
                z_index: 32,
                ..Default::default()
            },
            TextLayer {
                id: "headline-main".into(),
                role: "headline".into(),
                text: "STRATEGI GILA!".into(),
                font_family: "ArchivoBlack".into(),
                font_size: 104.0,
                x: 0.05,
                y: 0.30,
                max_width: 0.52,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#00F5D4".into(),
                highlight_last_line: true,
                gradient_fill: true,
                stroke_width: 10.0,
                stroke_color: "#050214".into(),
                shadow_opacity: 0.90,
                shadow_offset_x: 6.0,
                shadow_offset_y: 8.0,
                shadow_blur: 12.0,
                rotation_deg: -2.0,
                z_index: 30,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Gaming,
            name: "Gaming".into(),
            description: "High-energy cyber neon, diagonal action split, crisp sharpening & bold esports typography.".into(),
            headline_strategy: "2–4 kata hype/clutch/meta singkat yang memicu adrenalin & rasa penasaran.".into(),
            recommended_layout: "Asymmetric Action Split (Teks kiri miring dinamis + Subjek/Gameplay kanan)".into(),
            default_font: "ArchivoBlack".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_podcast() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#F8FAFC".into(),
        accent_highlight: "#F59E0B".into(),
        secondary_accent: "#EA580C".into(),
        background_tint: "#120D0A".into(),
        stroke_color: "#090706".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#F59E0B".into(),
        badge_text: "#090706".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.64,
        focal_y: 0.38,
        subject_scale: 1.12,
        pan_x: 0.0,
        pan_y: 0.0,
        negative_space_scrim: 0.84,
        scrim_direction: "left".into(),
        depth_of_field_blur: 8.0,
        subject_focus_radius: 0.36,
        dynamic_framing: false,
        border_px: 0,
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.60,
        contrast: 1.18,
        brightness: 0.01,
        saturation: 1.12,
        warmth: 0.16,
        cinematic_lighting: 0.52,
        subject_isolation: 0.55,
        vignette: 0.45,
        color_grading: 0.40,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Podcast,
        variation_type: VariationType::CinematicProfessional,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "podcast-accent".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.28,
            width: 0.11,
            height: 0.012,
            color: "#F59E0B".into(),
            secondary_color: "#EA580C".into(),
            opacity: 0.95,
            z_index: 20,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "FAKTA PAHITNYA…".into(),
            font_family: "Anton".into(),
            font_size: 96.0,
            x: 0.06,
            y: 0.33,
            max_width: 0.50,
            align: TextAlign::Left,
            color: "#F8FAFC".into(),
            highlight_color: "#F59E0B".into(),
            highlight_last_line: true,
            gradient_fill: false,
            stroke_width: 7.0,
            stroke_color: "#090706".into(),
            shadow_opacity: 0.85,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Podcast,
            name: "Podcast".into(),
            description: "Warm studio key lighting, shallow depth of field, intimate speaker focus & bold confession hook.".into(),
            headline_strategy: "Kutipan pengakuan tajam atau pernyataan kontroversial jujur dalam 3–4 kata.".into(),
            recommended_layout: "Studio Rule-of-Thirds (Wajah pembicara tajam di kanan + ruang gelap hangat di kiri)".into(),
            default_font: "Anton".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_motivation() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#FACC15".into(),
        secondary_accent: "#CA8A04".into(),
        background_tint: "#08080A".into(),
        stroke_color: "#040405".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#CA8A04".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::LeftThird,
        focal_x: 0.36,
        focal_y: 0.40,
        subject_scale: 1.14,
        pan_x: 0.0,
        pan_y: 0.0,
        negative_space_scrim: 0.86,
        scrim_direction: "right".into(),
        depth_of_field_blur: 9.0,
        subject_focus_radius: 0.34,
        dynamic_framing: false,
        border_px: 0,
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.72,
        contrast: 1.32,
        brightness: -0.03,
        saturation: 0.82,
        warmth: 0.12,
        cinematic_lighting: 0.70,
        subject_isolation: 0.65,
        vignette: 0.58,
        color_grading: 0.52,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Motivation,
        variation_type: VariationType::CinematicProfessional,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "motiv-gold-line".into(),
            shape_type: "accent_bar".into(),
            x: 0.48,
            y: 0.30,
            width: 0.12,
            height: 0.010,
            color: "#FACC15".into(),
            secondary_color: "#CA8A04".into(),
            opacity: 0.95,
            z_index: 20,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "BERHENTI ALASAN.".into(),
            font_family: "BebasNeue".into(),
            font_size: 112.0,
            x: 0.48,
            y: 0.35,
            max_width: 0.46,
            align: TextAlign::Left,
            color: "#FFFFFF".into(),
            highlight_color: "#FACC15".into(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 6.0,
            stroke_color: "#040405".into(),
            letter_spacing: 2.5,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Motivation,
            name: "Motivation".into(),
            description: "Dramatic chiaroscuro contrast, desaturated obsidian shadows with golden rim highlights.".into(),
            headline_strategy: "Kalimat imperatif tegas 2–4 kata yang menggugah disiplin & mentalitas.".into(),
            recommended_layout: "Dramatic Chiaroscuro (Subjek kiri dramatis + Tipografi emas tinggi di kanan)".into(),
            default_font: "BebasNeue".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_business() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#F8FAFC".into(),
        accent_highlight: "#10B981".into(),
        secondary_accent: "#F59E0B".into(),
        background_tint: "#081815".into(),
        stroke_color: "#040B0A".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#10B981".into(),
        badge_text: "#04130F".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.66,
        focal_y: 0.40,
        subject_scale: 1.08,
        negative_space_scrim: 0.82,
        scrim_direction: "left".into(),
        depth_of_field_blur: 6.5,
        subject_focus_radius: 0.36,
        dynamic_framing: true,
        border_px: 0,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.65,
        contrast: 1.18,
        brightness: 0.02,
        saturation: 1.08,
        warmth: 0.02,
        cinematic_lighting: 0.42,
        subject_isolation: 0.50,
        vignette: 0.34,
        color_grading: 0.36,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Business,
        variation_type: VariationType::MinimalistPremium,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "biz-bar".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.25,
            width: 0.010,
            height: 0.44,
            color: "#10B981".into(),
            secondary_color: "#34D399".into(),
            opacity: 0.95,
            z_index: 20,
            ..Default::default()
        }],
        text_layers: vec![
            TextLayer {
                id: "biz-kicker".into(),
                role: "badge".into(),
                text: "STRATEGI SKALA".into(),
                font_family: "Poppins-SemiBold".into(),
                font_size: 26.0,
                x: 0.09,
                y: 0.25,
                max_width: 0.36,
                align: TextAlign::Left,
                color: "#04130F".into(),
                highlight_color: "#04130F".into(),
                highlight_last_line: false,
                stroke_width: 0.0,
                background_box: true,
                background_color: "#10B981".into(),
                background_opacity: 0.95,
                background_padding: 10.0,
                z_index: 32,
                ..Default::default()
            },
            TextLayer {
                id: "headline-main".into(),
                role: "headline".into(),
                text: "SISTEM 10X PROFIT".into(),
                font_family: "Poppins-ExtraBold".into(),
                font_size: 86.0,
                x: 0.09,
                y: 0.36,
                max_width: 0.48,
                align: TextAlign::Left,
                color: "#F8FAFC".into(),
                highlight_color: "#10B981".into(),
                highlight_last_line: true,
                gradient_fill: false,
                stroke_width: 6.0,
                stroke_color: "#040B0A".into(),
                z_index: 30,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Business,
            name: "Business".into(),
            description: "Executive emerald & slate authority palette, clean vertical rule bar & structured sans-serif.".into(),
            headline_strategy: "Angka konkret, leverage, atau kesalahan mahal dalam bisnis (3–5 kata kredibel).".into(),
            recommended_layout: "Executive Authority (Garis aksen vertikal hijau + metrik/insight di kiri, figur di kanan)".into(),
            default_font: "Poppins-ExtraBold".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_education() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#FDE047".into(),
        secondary_accent: "#38BDF8".into(),
        background_tint: "#0B1930".into(),
        stroke_color: "#060E1C".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#0284C7".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.64,
        focal_y: 0.42,
        subject_scale: 1.06,
        negative_space_scrim: 0.78,
        scrim_direction: "left".into(),
        depth_of_field_blur: 5.0,
        subject_focus_radius: 0.38,
        dynamic_framing: true,
        border_px: 0,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.65,
        contrast: 1.15,
        brightness: 0.03,
        saturation: 1.16,
        warmth: -0.02,
        cinematic_lighting: 0.38,
        subject_isolation: 0.45,
        vignette: 0.26,
        color_grading: 0.28,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Education,
        variation_type: VariationType::CinematicProfessional,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "edu-frame".into(),
            shape_type: "corner_frame".into(),
            x: 0.04,
            y: 0.06,
            width: 0.92,
            height: 0.88,
            color: "#38BDF8".into(),
            secondary_color: "#FDE047".into(),
            opacity: 0.45,
            stroke_width: 4.0,
            z_index: 18,
            ..Default::default()
        }],
        text_layers: vec![
            TextLayer {
                id: "edu-badge".into(),
                role: "badge".into(),
                text: "PENJELASAN CEPAT".into(),
                font_family: "Poppins-SemiBold".into(),
                font_size: 26.0,
                x: 0.07,
                y: 0.22,
                max_width: 0.38,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#FFFFFF".into(),
                highlight_last_line: false,
                stroke_width: 0.0,
                background_box: true,
                background_color: "#0284C7".into(),
                background_opacity: 0.92,
                background_padding: 10.0,
                z_index: 32,
                ..Default::default()
            },
            TextLayer {
                id: "headline-main".into(),
                role: "headline".into(),
                text: "KENAPA BISA GINI?".into(),
                font_family: "Poppins-ExtraBold".into(),
                font_size: 88.0,
                x: 0.07,
                y: 0.34,
                max_width: 0.49,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#FDE047".into(),
                highlight_last_line: true,
                stroke_width: 7.0,
                stroke_color: "#060E1C".into(),
                z_index: 30,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Education,
            name: "Education".into(),
            description: "High-clarity cobalt blue & warm yellow curiosity contrast with structured explainer framing.".into(),
            headline_strategy: "Pertanyaan 'Kenapa/Bagaimana' atau pembongkaran miskonsepsi populer (3–5 kata).".into(),
            recommended_layout: "Clarity Explainer (Corner bracket + badge topik + pertanyaan kuning kontras tinggi)".into(),
            default_font: "Poppins-ExtraBold".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_news() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#EF4444".into(),
        secondary_accent: "#FACC15".into(),
        background_tint: "#18080A".into(),
        stroke_color: "#090406".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#DC2626".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::CenterFocus,
        focal_x: 0.50,
        focal_y: 0.34,
        subject_scale: 1.06,
        negative_space_scrim: 0.88,
        scrim_direction: "bottom".into(),
        depth_of_field_blur: 3.5,
        subject_focus_radius: 0.45,
        dynamic_framing: true,
        border_px: 6,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.80,
        contrast: 1.22,
        brightness: 0.0,
        saturation: 1.14,
        warmth: -0.04,
        cinematic_lighting: 0.35,
        subject_isolation: 0.45,
        vignette: 0.40,
        color_grading: 0.30,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::News,
        variation_type: VariationType::BoldViralStyle,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "news-lower-bar".into(),
            shape_type: "rect".into(),
            x: 0.04,
            y: 0.64,
            width: 0.78,
            height: 0.26,
            color: "#0B0F19".into(),
            secondary_color: "#DC2626".into(),
            opacity: 0.88,
            z_index: 18,
            ..Default::default()
        }],
        text_layers: vec![
            TextLayer {
                id: "news-breaking".into(),
                role: "badge".into(),
                text: "SOROTAN UTAMA".into(),
                font_family: "Anton".into(),
                font_size: 28.0,
                x: 0.06,
                y: 0.56,
                max_width: 0.35,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#FFFFFF".into(),
                highlight_last_line: false,
                stroke_width: 0.0,
                background_box: true,
                background_color: "#DC2626".into(),
                background_opacity: 0.98,
                background_padding: 11.0,
                letter_spacing: 1.5,
                z_index: 32,
                ..Default::default()
            },
            TextLayer {
                id: "headline-main".into(),
                role: "headline".into(),
                text: "DAMPAK BESARNYA TERUNGKAP".into(),
                font_family: "Anton".into(),
                font_size: 82.0,
                x: 0.06,
                y: 0.67,
                max_width: 0.74,
                align: TextAlign::Left,
                color: "#FFFFFF".into(),
                highlight_color: "#FACC15".into(),
                highlight_last_line: true,
                stroke_width: 5.0,
                stroke_color: "#05070B".into(),
                z_index: 30,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::News,
            name: "News".into(),
            description: "Broadcast editorial lower-third authority banner, crimson breaking badge & crisp documentary clarity.".into(),
            headline_strategy: "Headline faktual mendesak dan padat tanpa clickbait palsu (3–5 kata).".into(),
            recommended_layout: "Broadcast Lower-Third (Subjek penuh di atas + banner berita merah/gelap di kiri-bawah aman dari durasi YT)".into(),
            default_font: "Anton".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_entertainment() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#FFBE0B".into(),
        secondary_accent: "#FB5607".into(),
        background_tint: "#1F0A24".into(),
        stroke_color: "#0E0312".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#FB5607".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.63,
        focal_y: 0.38,
        subject_scale: 1.15,
        negative_space_scrim: 0.74,
        scrim_direction: "left".into(),
        depth_of_field_blur: 6.0,
        subject_focus_radius: 0.38,
        dynamic_framing: true,
        border_px: 6,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.78,
        contrast: 1.22,
        brightness: 0.04,
        saturation: 1.34,
        warmth: 0.10,
        cinematic_lighting: 0.55,
        subject_isolation: 0.60,
        vignette: 0.32,
        color_grading: 0.45,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Entertainment,
        variation_type: VariationType::BoldViralStyle,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "ent-orb".into(),
            shape_type: "glow_orb".into(),
            x: 0.02,
            y: 0.22,
            width: 0.38,
            height: 0.52,
            color: "#FB5607".into(),
            secondary_color: "#FFBE0B".into(),
            opacity: 0.30,
            z_index: 10,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "GAK NYANGKA BANGET!".into(),
            font_family: "ArchivoBlack".into(),
            font_size: 98.0,
            x: 0.05,
            y: 0.30,
            max_width: 0.50,
            align: TextAlign::Left,
            color: "#FFFFFF".into(),
            highlight_color: "#FFBE0B".into(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 9.0,
            stroke_color: "#0E0312".into(),
            rotation_deg: -1.5,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Entertainment,
            name: "Entertainment".into(),
            description: "Vibrant sunset amber & magenta pop, expressive subject close-up & energetic creator typography.".into(),
            headline_strategy: "Twist cerita, momen tak terduga, atau kalimat ekspresif singkat (3–4 kata).".into(),
            recommended_layout: "Creator Pop Close-Up (Ekspresi besar kanan + glow hangat + teks bertumpuk punchy)".into(),
            default_font: "ArchivoBlack".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_technology() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#F8FAFC".into(),
        accent_highlight: "#22D3EE".into(),
        secondary_accent: "#818CF8".into(),
        background_tint: "#07101E".into(),
        stroke_color: "#030712".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#0891B2".into(),
        badge_text: "#ECFEFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.65,
        focal_y: 0.42,
        subject_scale: 1.08,
        negative_space_scrim: 0.80,
        scrim_direction: "left".into(),
        depth_of_field_blur: 7.0,
        subject_focus_radius: 0.36,
        dynamic_framing: true,
        border_px: 0,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.85,
        contrast: 1.20,
        brightness: 0.01,
        saturation: 1.15,
        warmth: -0.14,
        cinematic_lighting: 0.58,
        subject_isolation: 0.56,
        vignette: 0.36,
        color_grading: 0.48,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Technology,
        variation_type: VariationType::MinimalistPremium,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![
            ShapeLayer {
                id: "tech-glow".into(),
                shape_type: "glow_orb".into(),
                x: 0.58,
                y: 0.20,
                width: 0.34,
                height: 0.54,
                color: "#22D3EE".into(),
                secondary_color: "#818CF8".into(),
                opacity: 0.28,
                z_index: 9,
                ..Default::default()
            },
            ShapeLayer {
                id: "tech-pill-bar".into(),
                shape_type: "accent_bar".into(),
                x: 0.06,
                y: 0.28,
                width: 0.12,
                height: 0.010,
                color: "#22D3EE".into(),
                secondary_color: "#818CF8".into(),
                opacity: 0.95,
                z_index: 20,
                ..Default::default()
            },
        ],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "ERA BARU AI!".into(),
            font_family: "Poppins-ExtraBold".into(),
            font_size: 92.0,
            x: 0.06,
            y: 0.33,
            max_width: 0.48,
            align: TextAlign::Left,
            color: "#F8FAFC".into(),
            highlight_color: "#22D3EE".into(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 6.0,
            stroke_color: "#030712".into(),
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Technology,
            name: "Technology".into(),
            description: "Sleek cyan & indigo futuristic grade, crisp micro-contrast & modern flagship tech typography.".into(),
            headline_strategy: "Verdict jujur, lompatan teknologi, atau perbandingan tajam (2–4 kata bersih).".into(),
            recommended_layout: "Flagship Tech Spotlight (Cyan rim glow di belakang objek/subjek + tipografi futuristik bersih)".into(),
            default_font: "Poppins-ExtraBold".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_reaction() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFFFF".into(),
        accent_highlight: "#FFD60A".into(),
        secondary_accent: "#EF4444".into(),
        background_tint: "#1A0B08".into(),
        stroke_color: "#080404".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#EF4444".into(),
        badge_text: "#FFFFFF".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::LeftThird,
        focal_x: 0.34,
        focal_y: 0.38,
        subject_scale: 1.22,
        negative_space_scrim: 0.72,
        scrim_direction: "right".into(),
        depth_of_field_blur: 6.0,
        subject_focus_radius: 0.36,
        dynamic_framing: true,
        border_px: 8,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.90,
        contrast: 1.25,
        brightness: 0.03,
        saturation: 1.32,
        warmth: 0.08,
        cinematic_lighting: 0.55,
        subject_isolation: 0.72,
        vignette: 0.35,
        color_grading: 0.42,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Reaction,
        variation_type: VariationType::BoldViralStyle,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "react-arrow".into(),
            shape_type: "arrow".into(),
            x: 0.44,
            y: 0.20,
            width: 0.11,
            height: 0.11,
            color: "#EF4444".into(),
            secondary_color: "#FFD60A".into(),
            opacity: 0.96,
            rotation_deg: -18.0,
            z_index: 25,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "KOK BISA GINI?!".into(),
            font_family: "Anton".into(),
            font_size: 106.0,
            x: 0.47,
            y: 0.34,
            max_width: 0.47,
            align: TextAlign::Left,
            color: "#FFFFFF".into(),
            highlight_color: "#FFD60A".into(),
            highlight_last_line: true,
            gradient_fill: true,
            stroke_width: 10.0,
            stroke_color: "#080404".into(),
            rotation_deg: 1.5,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Reaction,
            name: "Reaction".into(),
            description: "Close-up expressive face isolation, directional callout arrow & high-impact viral yellow/red text.".into(),
            headline_strategy: "Reaksi spontan emosional 2–4 kata yang memancing penonton ikut melihat momennya.".into(),
            recommended_layout: "Expressive Face + Callout (Wajah close-up kiri + panah aksen + headline kanan)".into(),
            default_font: "Anton".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_documentary() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#F1F5F9".into(),
        accent_highlight: "#EAB308".into(),
        secondary_accent: "#0D9488".into(),
        background_tint: "#071318".into(),
        stroke_color: "#03070A".into(),
        shadow_color: "#000000".into(),
        badge_bg: "#0F766E".into(),
        badge_text: "#F8FAFC".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.62,
        focal_y: 0.42,
        subject_scale: 1.05,
        negative_space_scrim: 0.82,
        scrim_direction: "left".into(),
        depth_of_field_blur: 5.5,
        subject_focus_radius: 0.40,
        dynamic_framing: false,
        border_px: 0,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.58,
        contrast: 1.24,
        brightness: -0.02,
        saturation: 0.94,
        warmth: -0.06,
        cinematic_lighting: 0.64,
        subject_isolation: 0.52,
        vignette: 0.52,
        color_grading: 0.60,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Documentary,
        variation_type: VariationType::CinematicProfessional,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "doc-rule".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.31,
            width: 0.09,
            height: 0.008,
            color: "#EAB308".into(),
            secondary_color: "#0D9488".into(),
            opacity: 0.90,
            z_index: 20,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "MISTERI YANG HILANG".into(),
            font_family: "BebasNeue".into(),
            font_size: 102.0,
            x: 0.06,
            y: 0.35,
            max_width: 0.48,
            align: TextAlign::Left,
            color: "#F1F5F9".into(),
            highlight_color: "#EAB308".into(),
            highlight_last_line: true,
            stroke_width: 6.0,
            stroke_color: "#03070A".into(),
            letter_spacing: 2.0,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Documentary,
            name: "Documentary".into(),
            description: "Anamorphic teal-and-amber film grade, atmospheric vignette & cinematic festival title typography.".into(),
            headline_strategy: "Intrik sejarah/investigasi mendalam 3–4 kata bernuansa sinematik.".into(),
            recommended_layout: "Anamorphic Storytelling (Atmosfer film luas + tipografi dokumenter elegan di ruang negatif)".into(),
            default_font: "BebasNeue".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_lifestyle() -> NichePresetBundle {
    let palette = ColorPalette {
        primary_text: "#FFFBEB".into(),
        accent_highlight: "#FDBA74".into(),
        secondary_accent: "#FB7185".into(),
        background_tint: "#1C1412".into(),
        stroke_color: "#140D0B".into(),
        shadow_color: "#0C0807".into(),
        badge_bg: "#EA580C".into(),
        badge_text: "#FFFBEB".into(),
    };
    let composition = CompositionConfig {
        rule_of_thirds: true,
        subject_side: SubjectSide::RightThird,
        focal_x: 0.62,
        focal_y: 0.42,
        subject_scale: 1.06,
        negative_space_scrim: 0.66,
        scrim_direction: "left".into(),
        depth_of_field_blur: 6.5,
        subject_focus_radius: 0.40,
        dynamic_framing: false,
        border_px: 0,
        ..Default::default()
    };
    let enhancement = ImageEnhancementConfig {
        sharpen: 0.50,
        contrast: 1.10,
        brightness: 0.04,
        saturation: 1.12,
        warmth: 0.20,
        cinematic_lighting: 0.36,
        subject_isolation: 0.42,
        vignette: 0.24,
        color_grading: 0.34,
        auto_color_correct: true,
    };
    let design = DesignConfig {
        niche: NicheId::Lifestyle,
        variation_type: VariationType::MinimalistPremium,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        shape_layers: vec![ShapeLayer {
            id: "life-pill".into(),
            shape_type: "accent_bar".into(),
            x: 0.06,
            y: 0.32,
            width: 0.08,
            height: 0.010,
            color: "#FDBA74".into(),
            secondary_color: "#FB7185".into(),
            opacity: 0.92,
            z_index: 20,
            ..Default::default()
        }],
        text_layers: vec![TextLayer {
            id: "headline-main".into(),
            role: "headline".into(),
            text: "HIDUP LEBIH TENANG".into(),
            font_family: "Poppins-SemiBold".into(),
            font_size: 80.0,
            x: 0.06,
            y: 0.36,
            max_width: 0.46,
            align: TextAlign::Left,
            color: "#FFFBEB".into(),
            highlight_color: "#FDBA74".into(),
            highlight_last_line: true,
            stroke_width: 5.0,
            stroke_color: "#140D0B".into(),
            shadow_opacity: 0.72,
            z_index: 30,
            ..Default::default()
        }],
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Lifestyle,
            name: "Lifestyle".into(),
            description: "Warm golden-hour editorial tone, airy negative space & clean approachable modern typography.".into(),
            headline_strategy: "Transformasi personal, kebiasaan positif, atau cerita hangat yang relatable (3–4 kata).".into(),
            recommended_layout: "Editorial Golden Hour (Tone hangat lembut + tipografi bersih tidak berlebihan)".into(),
            default_font: "Poppins-SemiBold".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}

fn build_custom() -> NichePresetBundle {
    let palette = ColorPalette::default();
    let composition = CompositionConfig::default();
    let enhancement = ImageEnhancementConfig::default();
    let design = DesignConfig {
        niche: NicheId::Custom,
        variation_type: VariationType::CinematicProfessional,
        palette: palette.clone(),
        composition: composition.clone(),
        enhancement: enhancement.clone(),
        ..Default::default()
    };
    NichePresetBundle {
        summary: PresetSummary {
            id: NicheId::Custom,
            name: "Custom".into(),
            description: "Kanvas studio fleksibel dengan kontrol penuh warna, font, komposisi, dan efek visual.".into(),
            headline_strategy: "Bebas kustomisasi 3–5 kata tajam sesuai identitas visual brand Anda.".into(),
            recommended_layout: "Customizable Studio Grid (Rule-of-thirds fleksibel kiri/kanan/tengah)".into(),
            default_font: "Anton".into(),
            palette,
            composition,
            enhancement,
        },
        default_design: design,
    }
}
