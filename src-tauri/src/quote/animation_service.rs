//! Quote Animation Engine (`AnimationService`) for AryoClip Quote Video Generator.
//!
//! Provides 10 studio text animation templates as ASS override tags, plus:
//! - Automatic text wrapping tuned for smartphone legibility.
//! - Dynamic font sizing based on character length & video aspect ratio.
//! - Smartphone safe area margins (TikTok / Reels / Shorts UI safe zones).
//! - Responsive positioning (`top`, `top_center`, `center`, `bottom`).

use crate::quote::models::{QuoteAnimation, VideoRatio};

#[derive(Debug, Clone)]
pub struct TextLayoutSpec {
    pub font_size: u32,
    pub margin_l: u32,
    pub margin_r: u32,
    pub margin_v: u32,
    pub alignment: u8, // ASS numpad alignment: 2=bottom, 5=center, 8=top
    pub line_spacing: i32,
    pub char_spacing: f32,
    pub max_chars_per_line: usize,
}

pub struct AnimationService;

impl AnimationService {
    /// Computes responsive safe-area layout & dynamic font sizing for any ratio and text length.
    pub fn compute_layout(
        ratio: VideoRatio,
        text: &str,
        base_font_size: u32,
        position: &str,
    ) -> TextLayoutSpec {
        let (w, h) = ratio.dimensions();
        let char_count = text.chars().count();

        // Dynamic font sizing so long quotes remain readable without overflowing safe zones
        let scale = if char_count > 140 {
            0.78
        } else if char_count > 90 {
            0.88
        } else if char_count < 35 {
            1.12
        } else {
            1.0
        };
        let ratio_factor = match ratio {
            VideoRatio::Portrait916 => 1.0,
            VideoRatio::Landscape169 => 1.08,
            VideoRatio::Square11 => 0.94,
        };
        let font_size = ((base_font_size.clamp(28, 96) as f32) * scale * ratio_factor)
            .round()
            .clamp(30.0, 96.0) as u32;

        // Smartphone safe margins (keeps text clear of TikTok/Reels right-hand buttons & bottom caption)
        let margin_l = (w as f32 * 0.09).round() as u32;
        let margin_r = (w as f32 * 0.09).round() as u32;
        let (alignment, margin_v) = match position.trim().to_ascii_lowercase().as_str() {
            "top" | "top_center" => (8u8, (h as f32 * 0.16).round() as u32),
            "bottom" => (2u8, (h as f32 * 0.22).round() as u32),
            _ => (5u8, (h as f32 * 0.12).round() as u32),
        };

        let max_chars_per_line = match ratio {
            VideoRatio::Portrait916 => 24,
            VideoRatio::Square11 => 28,
            VideoRatio::Landscape169 => 42,
        };

        TextLayoutSpec {
            font_size,
            margin_l,
            margin_r,
            margin_v,
            alignment,
            line_spacing: 6,
            char_spacing: 0.5,
            max_chars_per_line,
        }
    }

    /// Wraps text naturally on word boundaries using ASS `\N` line breaks.
    pub fn wrap_text(text: &str, max_chars_per_line: usize) -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return String::new();
        }
        let limit = max_chars_per_line.max(12);
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();

        for w in words {
            if current.is_empty() {
                current.push_str(w);
            } else if current.chars().count() + 1 + w.chars().count() <= limit {
                current.push(' ');
                current.push_str(w);
            } else {
                lines.push(current);
                current = w.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
        lines.join("\\N")
    }

    /// Generates ASS override animation tag prefix for any of the 10 built-in animation templates.
    pub fn ass_animation_tag(
        animation: &QuoteAnimation,
        ratio: VideoRatio,
        position: &str,
        duration_ms: u32,
        accent_ass_bgr: &str,
    ) -> String {
        let (w, h) = ratio.dimensions();
        let cx = w / 2;
        let cy = match position.trim().to_ascii_lowercase().as_str() {
            "top" | "top_center" => (h as f32 * 0.24) as u32,
            "bottom" => (h as f32 * 0.76) as u32,
            _ => h / 2,
        };
        let intro = 420u32.min(duration_ms / 3).max(120);
        let outro = 360u32.min(duration_ms / 4).max(120);

        match animation {
            QuoteAnimation::FadeIn => format!("{{\\fad({intro},220)}}"),
            QuoteAnimation::FadeOut => format!("{{\\fad(120,{outro})}}"),
            QuoteAnimation::Typewriter => format!("{{\\fad(120,180)\\fsp1}}"),
            QuoteAnimation::WordReveal => format!("{{\\fad(150,200)\\fscx96\\fscy96\\t(0,{intro},\\fscx100\\fscy100)}}"),
            QuoteAnimation::ZoomIn => format!(
                "{{\\fad({intro},220)\\fscx86\\fscy86\\t(0,{duration_ms},\\fscx104\\fscy104)}}"
            ),
            QuoteAnimation::SlideUp => {
                let start_y = (cy + 56).min(h - 40);
                format!("{{\\fad({intro},220)\\move({cx},{start_y},{cx},{cy},0,{intro})}}")
            }
            QuoteAnimation::SlideLeft => {
                let start_x = (cx + 90).min(w - 40);
                format!("{{\\fad({intro},220)\\move({start_x},{cy},{cx},{cy},0,{intro})}}")
            }
            QuoteAnimation::CinematicReveal => format!(
                "{{\\fad({intro},{outro})\\fsp6\\blur4\\t(0,{intro},\\fsp0.5\\blur0)}}"
            ),
            QuoteAnimation::BlurReveal => format!(
                "{{\\fad({intro},{outro})\\blur8\\t(0,{intro},\\blur0)}}"
            ),
            QuoteAnimation::HighlightAnimation => format!(
                "{{\\fad({intro},220)\\1c&H00FFFFFF&\\t(0,{intro},\\1c{accent_ass_bgr}\\fscx105\\fscy105)\\t({intro},{},\\1c&H00FFFFFF&\\fscx100\\fscy100)}}",
                intro + 300
            ),
        }
    }

    /// Formats text for Typewriter or WordReveal incremental ASS karaoke-style reveal.
    pub fn format_animated_text(
        animation: &QuoteAnimation,
        wrapped_text: &str,
        duration_cs: u32,
    ) -> String {
        match animation {
            QuoteAnimation::Typewriter => {
                let chars: Vec<char> = wrapped_text.chars().collect();
                let step = (duration_cs / chars.len().max(1) as u32).clamp(2, 12);
                let mut out = String::new();
                let mut i = 0;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == 'N' {
                        out.push_str("\\N");
                        i += 2;
                        continue;
                    }
                    out.push_str(&format!("{{\\k{step}}}{}", chars[i]));
                    i += 1;
                }
                out
            }
            QuoteAnimation::WordReveal => {
                let tokens: Vec<&str> = wrapped_text.split(' ').collect();
                let step = (duration_cs / tokens.len().max(1) as u32).clamp(8, 45);
                tokens
                    .into_iter()
                    .map(|t| format!("{{\\kf{step}}}{t}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            _ => wrapped_text.to_string(),
        }
    }
}
