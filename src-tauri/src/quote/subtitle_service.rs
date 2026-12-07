//! Automatic Subtitle Engine (`SubtitleService`) for AryoClip Quote Video Generator.
//!
//! Generates smartphone-legible ASS (Advanced SubStation Alpha) subtitle files synchronized
//! to scene/voice-over timing with support for:
//! - Word-by-word subtitle
//! - Sentence-by-sentence subtitle
//! - Highlight keywords
//! - Karaoke animation
//! - Custom font, custom font size, outline, shadow, background box, and position adjustment.

use std::fs;
use std::path::Path;

use crate::quote::animation_service::AnimationService;
use crate::quote::models::{QuoteAnimation, QuoteScene, SubtitleMode, VideoRatio};
use crate::quote::QuoteResult;

#[derive(Debug, Clone)]
pub struct SubtitleStyleConfig {
    pub mode: SubtitleMode,
    pub font_name: String,
    pub font_size: u32,
    pub primary_hex: String,
    pub accent_hex: String,
    pub outline_px: f32,
    pub shadow_px: f32,
    pub background_box: bool,
    pub position: String,
    pub keywords: Vec<String>,
    pub animation: QuoteAnimation,
}

impl Default for SubtitleStyleConfig {
    fn default() -> Self {
        Self {
            mode: SubtitleMode::KaraokeStyle,
            font_name: "Poppins-ExtraBold".into(),
            font_size: 58,
            primary_hex: "#FFFFFF".into(),
            accent_hex: "#F59E0B".into(),
            outline_px: 3.0,
            shadow_px: 2.5,
            background_box: false,
            position: "center".into(),
            keywords: Vec::new(),
            animation: QuoteAnimation::CinematicReveal,
        }
    }
}

pub struct SubtitleService;

impl SubtitleService {
    /// Generates an ASS subtitle file on disk synchronized with `scenes`.
    pub fn generate_ass_file(
        scenes: &[QuoteScene],
        ratio: VideoRatio,
        style: &SubtitleStyleConfig,
        out_path: &Path,
    ) -> QuoteResult<String> {
        let ass = Self::build_ass_content(scenes, ratio, style);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &ass)?;
        Ok(ass)
    }

    /// Pure function building ASS subtitle script (directly testable in unit tests).
    pub fn build_ass_content(
        scenes: &[QuoteScene],
        ratio: VideoRatio,
        style: &SubtitleStyleConfig,
    ) -> String {
        let (w, h) = ratio.dimensions();
        let sample_text = scenes
            .first()
            .map(|s| s.quote_text.as_str())
            .unwrap_or("Quote");
        let layout = AnimationService::compute_layout(ratio, sample_text, style.font_size, &style.position);

        let primary_bgr = hex_to_ass_color(&style.primary_hex, 0x00);
        let accent_bgr = hex_to_ass_color(&style.accent_hex, 0x00);
        let outline_bgr = "&H00000000";
        let back_bgr = if style.background_box { "&H70000000" } else { "&H90000000" };
        let border_style = if style.background_box { 3 } else { 1 };

        let mut lines = vec![
            "[Script Info]".to_string(),
            "Title: AryoClip AI Quote Video".to_string(),
            "ScriptType: v4.00+".to_string(),
            format!("PlayResX: {w}"),
            format!("PlayResY: {h}"),
            "WrapStyle: 2".to_string(),
            "ScaledBorderAndShadow: yes".to_string(),
            String::new(),
            "[V4+ Styles]".to_string(),
            "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding".to_string(),
            format!(
                "Style: Quote,{},{},{},{},{},{},-1,0,0,0,100,100,{:.1},0,{},{:.1},{:.1},{},{},{},{},1",
                style.font_name,
                layout.font_size,
                primary_bgr,
                accent_bgr,
                outline_bgr,
                back_bgr,
                layout.char_spacing,
                border_style,
                style.outline_px,
                style.shadow_px,
                layout.alignment,
                layout.margin_l,
                layout.margin_r,
                layout.margin_v
            ),
            String::new(),
            "[Events]".to_string(),
            "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text".to_string(),
        ];

        for sc in scenes {
            let text = sc.quote_text.trim();
            if text.is_empty() {
                continue;
            }
            let sc_anim = QuoteAnimation::from_str_loose(&sc.animation);
            let sc_layout = AnimationService::compute_layout(ratio, text, style.font_size, &sc.text_position);
            let dur_s = (sc.end_s - sc.start_s).max(0.5);
            let dur_ms = (dur_s * 1000.0).round() as u32;
            let dur_cs = (dur_s * 100.0).round() as u32;

            match style.mode {
                SubtitleMode::WordByWord => {
                    let words: Vec<&str> = text.split_whitespace().collect();
                    let per_word = dur_s / (words.len().max(1) as f64);
                    for (idx, word) in words.iter().enumerate() {
                        let ws = sc.start_s + per_word * (idx as f64);
                        let we = (ws + per_word).min(sc.end_s);
                        let is_kw = is_keyword(word, &style.keywords);
                        let color_tag = if is_kw {
                            format!("{{\\1c{accent_bgr}\\fscx108\\fscy108}}")
                        } else {
                            String::new()
                        };
                        lines.push(format!(
                            "Dialogue: 0,{},{},Quote,,0,0,0,,{{\\fad(60,60)}}{}{}",
                            fmt_ass_time(ws),
                            fmt_ass_time(we),
                            color_tag,
                            escape_ass(word)
                        ));
                    }
                }
                SubtitleMode::KaraokeStyle => {
                    let anim_tag = AnimationService::ass_animation_tag(
                        &sc_anim,
                        ratio,
                        &sc.text_position,
                        dur_ms,
                        &accent_bgr,
                    );
                    let wrapped = AnimationService::wrap_text(&escape_ass(text), sc_layout.max_chars_per_line);
                    let words: Vec<&str> = wrapped.split(' ').collect();
                    let per_cs = (dur_cs / words.len().max(1) as u32).clamp(8, 80);
                    let karaoke: String = words
                        .into_iter()
                        .map(|w| format!("{{\\kf{per_cs}}}{w}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    lines.push(format!(
                        "Dialogue: 0,{},{},Quote,,0,0,0,,{}{}",
                        fmt_ass_time(sc.start_s),
                        fmt_ass_time(sc.end_s),
                        anim_tag,
                        karaoke
                    ));
                }
                SubtitleMode::HighlightKeyword => {
                    let anim_tag = AnimationService::ass_animation_tag(
                        &sc_anim,
                        ratio,
                        &sc.text_position,
                        dur_ms,
                        &accent_bgr,
                    );
                    let highlighted: String = text
                        .split_whitespace()
                        .map(|w| {
                            if is_keyword(w, &style.keywords) || w.chars().count() >= 8 {
                                format!("{{\\1c{accent_bgr}}}{}{{\\1c{primary_bgr}}}", escape_ass(w))
                            } else {
                                escape_ass(w)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    let wrapped = wrap_preserving_tags(&highlighted, sc_layout.max_chars_per_line);
                    lines.push(format!(
                        "Dialogue: 0,{},{},Quote,,0,0,0,,{}{}",
                        fmt_ass_time(sc.start_s),
                        fmt_ass_time(sc.end_s),
                        anim_tag,
                        wrapped
                    ));
                }
                SubtitleMode::SentenceBySentence => {
                    let anim_tag = AnimationService::ass_animation_tag(
                        &sc_anim,
                        ratio,
                        &sc.text_position,
                        dur_ms,
                        &accent_bgr,
                    );
                    let wrapped = AnimationService::wrap_text(&escape_ass(text), sc_layout.max_chars_per_line);
                    let animated = AnimationService::format_animated_text(&sc_anim, &wrapped, dur_cs);
                    lines.push(format!(
                        "Dialogue: 0,{},{},Quote,,0,0,0,,{}{}",
                        fmt_ass_time(sc.start_s),
                        fmt_ass_time(sc.end_s),
                        anim_tag,
                        animated
                    ));
                }
            }
        }

        lines.join("\n")
    }
}

fn is_keyword(word: &str, keywords: &[String]) -> bool {
    let clean: String = word
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    if clean.is_empty() {
        return false;
    }
    keywords
        .iter()
        .any(|k| k.trim().to_lowercase() == clean)
}

fn escape_ass(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\r', "")
        .replace('\n', " ")
}

fn wrap_preserving_tags(tagged: &str, max_chars: usize) -> String {
    let words: Vec<&str> = tagged.split(' ').collect();
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut visible_len = 0usize;
    for w in words {
        let plain_len = strip_ass_tags_len(w);
        if visible_len > 0 && visible_len + 1 + plain_len > max_chars {
            lines.push(cur);
            cur = w.to_string();
            visible_len = plain_len;
        } else {
            if !cur.is_empty() {
                cur.push(' ');
                visible_len += 1;
            }
            cur.push_str(w);
            visible_len += plain_len;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.join("\\N")
}

fn strip_ass_tags_len(s: &str) -> usize {
    let mut count = 0;
    let mut in_tag = false;
    for c in s.chars() {
        if c == '{' {
            in_tag = true;
        } else if c == '}' {
            in_tag = false;
        } else if !in_tag {
            count += 1;
        }
    }
    count
}

/// Converts `#RRGGBB` into ASS `&HAABBGGRR` color string.
pub fn hex_to_ass_color(hex: &str, alpha: u8) -> String {
    let h = hex.trim().trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255);
        format!("&H{alpha:02X}{b:02X}{g:02X}{r:02X}")
    } else {
        format!("&H{alpha:02X}FFFFFF")
    }
}

pub fn fmt_ass_time(sec: f64) -> String {
    let s = sec.max(0.0);
    let hours = (s / 3600.0).floor() as u32;
    let mins = ((s % 3600.0) / 60.0).floor() as u32;
    let secs = (s % 60.0).floor() as u32;
    let cs = (((s - s.floor()) * 100.0).round() as u32).min(99);
    format!("{hours}:{mins:02}:{secs:02}.{cs:02}")
}
