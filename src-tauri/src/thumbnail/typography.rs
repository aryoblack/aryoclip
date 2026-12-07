//! Studio Typography Engine for AryoClip AI Thumbnail Generator.
//!
//! Uses `ab_glyph` for pure-Rust TrueType rasterization with:
//! - Bundled creator fonts (`Anton`, `ArchivoBlack`, `BebasNeue`, `Poppins-ExtraBold`, `Poppins-SemiBold`)
//! - Automatic text wrapping & iterative font-size fitting (`auto_fit`) so text never overflows
//! - Automatic WCAG contrast checking & adaptive soft contrast cushion
//! - Optional gradient/pill text background box, blurred drop shadow, thick creator outline stroke,
//!   two-tone last-line highlight, vertical gradient glyph fill, and rotation.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use image::RgbaImage;

use crate::thumbnail::composition::{blend_pixel, draw_rounded_gradient_rect, lerp_rgb};
use crate::thumbnail::enhancement::{box_blur_2pass, parse_hex_rgb};
use crate::thumbnail::models::{TextAlign, TextLayer};
use crate::thumbnail::{ThumbnailError, ThumbnailResult};

#[derive(Debug, Clone)]
pub struct RenderedTextBounds {
    pub layer_id: String,
    pub role: String,
    pub text: String,
    pub word_count: usize,
    pub effective_font_px: f32,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub measured_contrast_ratio: f32,
}

pub struct FontRegistry {
    fonts: HashMap<String, FontVec>,
    fallback_key: String,
}

impl FontRegistry {
    pub fn load(engine_dir: &Path) -> ThumbnailResult<Self> {
        let mut fonts = HashMap::new();
        let fonts_dir = engine_dir.join("fonts");
        let candidates = [
            ("Anton", "Anton-Regular.ttf"),
            ("ArchivoBlack", "ArchivoBlack-Regular.ttf"),
            ("BebasNeue", "BebasNeue-Regular.ttf"),
            ("Poppins-ExtraBold", "Poppins-ExtraBold.ttf"),
            ("Poppins-SemiBold", "Poppins-SemiBold.ttf"),
        ];

        for (key, filename) in candidates {
            let p = fonts_dir.join(filename);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if let Ok(fv) = FontVec::try_from_vec(bytes) {
                        fonts.insert(key.to_string(), fv);
                    }
                }
            }
        }

        // Fallback search in workspace `ui/fonts` or OS system fonts (for isolated unit tests)
        if fonts.is_empty() {
            for p in fallback_font_paths(engine_dir) {
                if p.is_file() {
                    if let Ok(bytes) = fs::read(&p) {
                        if let Ok(fv) = FontVec::try_from_vec(bytes) {
                            fonts.insert("Anton".to_string(), fv);
                            break;
                        }
                    }
                }
            }
        }

        let fallback_key = if fonts.contains_key("Anton") {
            "Anton".to_string()
        } else if let Some(k) = fonts.keys().next() {
            k.clone()
        } else {
            return Err(ThumbnailError::Font(
                "Tidak ditemukan file font TTF di engine/fonts maupun sistem".into(),
            ));
        };

        Ok(Self {
            fonts,
            fallback_key,
        })
    }

    pub fn get(&self, family: &str) -> &FontVec {
        let norm = match family.trim().to_ascii_lowercase().as_str() {
            "anton" | "anton-regular" => "Anton",
            "archivoblack" | "archivo black" | "archivoblack-regular" => "ArchivoBlack",
            "bebasneue" | "bebas neue" | "bebasneue-regular" => "BebasNeue",
            "poppins-extrabold" | "poppins extrabold" | "poppins bold" => "Poppins-ExtraBold",
            "poppins-semibold" | "poppins semibold" | "poppins" => "Poppins-SemiBold",
            _ => family.trim(),
        };
        self.fonts
            .get(norm)
            .or_else(|| self.fonts.get(&self.fallback_key))
            .expect("FontRegistry guaranteed non-empty")
    }

    pub fn available_families(&self) -> Vec<String> {
        let mut names: Vec<String> = self.fonts.keys().cloned().collect();
        names.sort();
        names
    }
}

fn fallback_font_paths(engine_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(parent) = engine_dir.parent() {
        out.push(parent.join("engine").join("fonts").join("Anton-Regular.ttf"));
        out.push(parent.join("ui").join("fonts").join("Poppins-SemiBold.ttf"));
    }
    out.push(PathBuf::from("C:\\Windows\\Fonts\\impact.ttf"));
    out.push(PathBuf::from("C:\\Windows\\Fonts\\segoeuib.ttf"));
    out.push(PathBuf::from("C:\\Windows\\Fonts\\arialbd.ttf"));
    out.push(PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"));
    out
}

/// Renders a `TextLayer` onto `canvas` with automatic wrapping, safe-area fitting,
/// WCAG contrast verification, stroke outline, drop shadow, and gradient/highlight fill.
pub fn render_text_layer(
    canvas: &mut RgbaImage,
    layer: &TextLayer,
    fonts: &FontRegistry,
) -> Option<RenderedTextBounds> {
    if !layer.visible {
        return None;
    }
    let raw_text = layer.text.trim();
    if raw_text.is_empty() {
        return None;
    }

    let display_text = if layer.uppercase {
        raw_text.to_uppercase()
    } else {
        raw_text.to_string()
    };
    let word_count = display_text.split_whitespace().count();

    let (cw, ch) = canvas.dimensions();
    let scale_factor = cw as f32 / 1280.0;
    let font = fonts.get(&layer.font_family);

    let max_box_w = (layer.max_width.clamp(0.18, 0.92) * cw as f32).max(120.0);
    let max_box_h = ch as f32 * 0.62;
    let letter_sp = layer.letter_spacing * scale_factor;
    let line_mult = layer.line_height.clamp(0.90, 1.50);

    let mut font_px = (layer.font_size.clamp(16.0, 220.0) * scale_factor).max(14.0);
    let mut wrapped_lines = wrap_text_lines(font, &display_text, font_px, letter_sp, max_box_w);

    // Iterative auto-fit so no line ever exceeds `max_box_w` or vertical safe margin
    if layer.auto_fit {
        for _ in 0..18 {
            let max_lw = wrapped_lines
                .iter()
                .map(|l| measure_line_width(font, l, font_px, letter_sp))
                .fold(0.0f32, f32::max);
            let total_h = wrapped_lines.len() as f32 * font_px * line_mult;
            if max_lw <= max_box_w && total_h <= max_box_h && wrapped_lines.len() <= 3 {
                break;
            }
            font_px *= 0.91;
            if font_px < 20.0 * scale_factor {
                break;
            }
            wrapped_lines = wrap_text_lines(font, &display_text, font_px, letter_sp, max_box_w);
        }
    }

    let line_step = font_px * line_mult;
    let line_widths: Vec<f32> = wrapped_lines
        .iter()
        .map(|l| measure_line_width(font, l, font_px, letter_sp))
        .collect();
    let block_w = line_widths.iter().copied().fold(0.0f32, f32::max).max(10.0);
    let block_h = (wrapped_lines.len() as f32 * line_step).max(font_px);

    // Compute safe anchor coordinates inside canvas margins [3.5% .. 96.5%]
    let safe_pad_x = cw as f32 * 0.035;
    let safe_pad_y = ch as f32 * 0.045;
    let anchor_x = layer.x * cw as f32;
    let mut block_x0 = match layer.align {
        TextAlign::Left => anchor_x,
        TextAlign::Center => anchor_x - block_w * 0.5,
        TextAlign::Right => anchor_x - block_w,
    };
    let mut block_y0 = layer.y * ch as f32;

    if layer.auto_fit {
        block_x0 = block_x0.clamp(safe_pad_x, (cw as f32 - safe_pad_x - block_w).max(safe_pad_x));
        block_y0 = block_y0.clamp(safe_pad_y, (ch as f32 - safe_pad_y - block_h).max(safe_pad_y));
    }

    let primary_rgb = parse_hex_rgb(&layer.color);
    let highlight_rgb = parse_hex_rgb(&layer.highlight_color);
    let stroke_rgb = parse_hex_rgb(&layer.stroke_color);

    // Sample background contrast underneath text bounding box BEFORE drawing text
    let pre_contrast = compute_region_contrast_ratio(
        canvas,
        primary_rgb,
        block_x0 as i32,
        block_y0 as i32,
        block_w as i32,
        block_h as i32,
    );

    // Automatic contrast protection: if background is busy/low-contrast (< 4.8:1) and no box is active,
    // softly darken the local background patch so text remains effortlessly readable on mobile!
    if !layer.background_box && pre_contrast < 4.8 {
        apply_adaptive_contrast_cushion(
            canvas,
            block_x0 - 18.0 * scale_factor,
            block_y0 - 12.0 * scale_factor,
            block_w + 36.0 * scale_factor,
            block_h + 24.0 * scale_factor,
            ((4.8 - pre_contrast) * 0.14).clamp(0.18, 0.52),
        );
    }

    // Optional explicit pill / gradient box behind text
    if layer.background_box {
        let pad = layer.background_padding.max(4.0) * scale_factor;
        let bg_col = parse_hex_rgb(&layer.background_color);
        let bg_col2 = [
            (bg_col[0] as f32 * 0.78) as u8,
            (bg_col[1] as f32 * 0.78) as u8,
            (bg_col[2] as f32 * 0.85) as u8,
        ];
        draw_rounded_gradient_rect(
            canvas,
            block_x0 - pad,
            block_y0 - pad * 0.65,
            block_w + pad * 2.0,
            block_h + pad * 1.35,
            10.0 * scale_factor,
            bg_col,
            bg_col2,
            layer.background_opacity.clamp(0.1, 1.0),
        );
    }

    // Build an offscreen buffer for the text block so drop shadow blur, multi-pass stroke, and optional rotation are ultra-clean
    let stroke_px = (layer.stroke_width.max(0.0) * scale_factor).round() as i32;
    let margin = (stroke_px as f32 + 26.0 * scale_factor).ceil() as u32;
    let buf_w = (block_w.ceil() as u32 + margin * 2).max(16);
    let buf_h = (block_h.ceil() as u32 + margin * 2).max(16);

    let mut fill_mask = vec![0.0f32; (buf_w * buf_h) as usize];
    let mut line_index_map = vec![0usize; (buf_w * buf_h) as usize];
    let mut glyph_rel_y = vec![0.0f32; (buf_w * buf_h) as usize];

    let scaled_font = font.as_scaled(PxScale::from(font_px));
    let ascent = scaled_font.ascent();

    for (line_idx, (line, &lw)) in wrapped_lines.iter().zip(line_widths.iter()).enumerate() {
        let line_x = margin as f32
            + match layer.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (block_w - lw) * 0.5,
                TextAlign::Right => block_w - lw,
            };
        let baseline_y = margin as f32 + line_idx as f32 * line_step + ascent * 0.92;
        let line_top_y = margin as f32 + line_idx as f32 * line_step;

        let mut pen_x = line_x;
        let mut prev_glyph: Option<ab_glyph::GlyphId> = None;

        for ch_c in line.chars() {
            let gid = scaled_font.glyph_id(ch_c);
            if let Some(prev) = prev_glyph {
                pen_x += scaled_font.kern(prev, gid);
            }
            let glyph = gid.with_scale_and_position(PxScale::from(font_px), point(pen_x, baseline_y));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px >= 0 && py >= 0 && px < buf_w as i32 && py < buf_h as i32 {
                        let idx = (py as u32 * buf_w + px as u32) as usize;
                        if cov > fill_mask[idx] {
                            fill_mask[idx] = cov;
                            line_index_map[idx] = line_idx;
                            glyph_rel_y[idx] = ((py as f32 - line_top_y) / font_px.max(1.0)).clamp(0.0, 1.0);
                        }
                    }
                });
            }
            pen_x += scaled_font.h_advance(gid) + letter_sp;
            prev_glyph = Some(gid);
        }
    }

    // Dilate `fill_mask` to create crisp Euclidean stroke mask (`stroke_px` radius)
    let mut stroke_mask = vec![0.0f32; (buf_w * buf_h) as usize];
    if stroke_px > 0 {
        let offsets = build_disk_offsets(stroke_px);
        for y in 0..buf_h as i32 {
            for x in 0..buf_w as i32 {
                let c_cov = fill_mask[(y as u32 * buf_w + x as u32) as usize];
                if c_cov <= 0.02 {
                    continue;
                }
                for &(ox, oy, edge_w) in &offsets {
                    let nx = x + ox;
                    let ny = y + oy;
                    if nx >= 0 && ny >= 0 && nx < buf_w as i32 && ny < buf_h as i32 {
                        let nidx = (ny as u32 * buf_w + nx as u32) as usize;
                        let val = (c_cov * edge_w).min(1.0);
                        if val > stroke_mask[nidx] {
                            stroke_mask[nidx] = val;
                        }
                    }
                }
            }
        }
    }

    // Soft drop shadow from combined silhouette
    if layer.shadow_opacity > 0.02 {
        let mut sh_img = RgbaImage::new(buf_w, buf_h);
        for i in 0..(buf_w * buf_h) as usize {
            let sil = fill_mask[i].max(stroke_mask[i]);
            if sil > 0.01 {
                let x = (i as u32) % buf_w;
                let y = (i as u32) / buf_w;
                sh_img.put_pixel(x, y, image::Rgba([0, 0, 0, (sil * 255.0) as u8]));
            }
        }
        let blur_r = ((layer.shadow_blur.max(0.0) * scale_factor * 0.45).round() as u32).clamp(1, 12);
        let sh_blurred = box_blur_2pass(&sh_img, blur_r);
        let sh_ox = (layer.shadow_offset_x * scale_factor).round() as i32;
        let sh_oy = (layer.shadow_offset_y * scale_factor).round() as i32;
        let base_dx = block_x0.round() as i32 - margin as i32;
        let base_dy = block_y0.round() as i32 - margin as i32;

        for by in 0..buf_h {
            for bx in 0..buf_w {
                let a_u8 = sh_blurred.get_pixel(bx, by)[3];
                if a_u8 > 1 {
                    let (rx, ry) = rotate_offset(
                        bx as f32 + sh_ox as f32,
                        by as f32 + sh_oy as f32,
                        buf_w as f32 * 0.5,
                        buf_h as f32 * 0.5,
                        layer.rotation_deg,
                    );
                    let a = (a_u8 as f32 / 255.0) * layer.shadow_opacity.clamp(0.0, 1.0);
                    blend_pixel(canvas, base_dx + rx, base_dy + ry, [0, 0, 0], a);
                }
            }
        }
    }

    // Composite stroke + gradient/two-tone glyph fill onto canvas
    let base_dx = block_x0.round() as i32 - margin as i32;
    let base_dy = block_y0.round() as i32 - margin as i32;
    let num_lines = wrapped_lines.len();

    for by in 0..buf_h {
        for bx in 0..buf_w {
            let idx = (by * buf_w + bx) as usize;
            let f_cov = fill_mask[idx];
            let s_cov = stroke_mask[idx];
            if f_cov <= 0.005 && s_cov <= 0.005 {
                continue;
            }
            let (rx, ry) = rotate_offset(
                bx as f32,
                by as f32,
                buf_w as f32 * 0.5,
                buf_h as f32 * 0.5,
                layer.rotation_deg,
            );
            let dst_x = base_dx + rx;
            let dst_y = base_dy + ry;

            if s_cov > 0.005 {
                blend_pixel(canvas, dst_x, dst_y, stroke_rgb, s_cov);
            }
            if f_cov > 0.005 {
                let l_idx = line_index_map[idx];
                let is_accent_line = layer.highlight_last_line
                    && ((num_lines == 1 && layer.role == "headline" && primary_rgb != highlight_rgb && layer.gradient_fill)
                        || (num_lines > 1 && l_idx == num_lines - 1));

                let base_col = if num_lines > 1 && l_idx == num_lines - 1 && layer.highlight_last_line {
                    highlight_rgb
                } else {
                    primary_rgb
                };

                let fill_col = if layer.gradient_fill {
                    let gy = glyph_rel_y[idx];
                    let top_tint = [
                        base_col[0].saturating_add(24),
                        base_col[1].saturating_add(24),
                        base_col[2].saturating_add(24),
                    ];
                    let bot_tint = if is_accent_line && num_lines == 1 {
                        lerp_rgb(base_col, highlight_rgb, 0.55)
                    } else {
                        [
                            (base_col[0] as f32 * 0.86) as u8,
                            (base_col[1] as f32 * 0.86) as u8,
                            (base_col[2] as f32 * 0.86) as u8,
                        ]
                    };
                    lerp_rgb(top_tint, bot_tint, gy)
                } else {
                    base_col
                };
                blend_pixel(canvas, dst_x, dst_y, fill_col, f_cov);
            }
        }
    }

    let effective_contrast = if stroke_px >= 4 || layer.background_box {
        // Stroke + backing guarantees high separation; combine measured background contrast with stroke contrast
        let stroke_contrast = contrast_ratio_rgb(primary_rgb, stroke_rgb);
        pre_contrast.max(stroke_contrast * 0.78)
    } else {
        pre_contrast
    };

    Some(RenderedTextBounds {
        layer_id: layer.id.clone(),
        role: layer.role.clone(),
        text: display_text,
        word_count,
        effective_font_px: font_px,
        x0: block_x0 / cw.max(1) as f32,
        y0: block_y0 / ch.max(1) as f32,
        x1: (block_x0 + block_w) / cw.max(1) as f32,
        y1: (block_y0 + block_h) / ch.max(1) as f32,
        measured_contrast_ratio: effective_contrast,
    })
}

fn wrap_text_lines(
    font: &FontVec,
    text: &str,
    font_px: f32,
    letter_sp: f32,
    max_width: f32,
) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();

    for w in words {
        let candidate = if current.is_empty() {
            w.to_string()
        } else {
            format!("{current} {w}")
        };
        let cw = measure_line_width(font, &candidate, font_px, letter_sp);
        if cw <= max_width || current.is_empty() {
            current = candidate;
        } else {
            lines.push(current);
            current = w.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn measure_line_width(font: &FontVec, text: &str, font_px: f32, letter_sp: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(font_px));
    let mut w = 0.0f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    let mut count = 0usize;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            w += scaled.kern(p, gid);
        }
        w += scaled.h_advance(gid);
        prev = Some(gid);
        count += 1;
    }
    if count > 1 {
        w += (count - 1) as f32 * letter_sp;
    }
    w
}

fn build_disk_offsets(radius: i32) -> Vec<(i32, i32, f32)> {
    let r = radius.clamp(1, 24);
    let r_f = r as f32;
    let mut out = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            if d <= r_f + 0.5 {
                let edge_w = (r_f + 0.6 - d).clamp(0.0, 1.0);
                out.push((dx, dy, edge_w));
            }
        }
    }
    out
}

fn rotate_offset(x: f32, y: f32, cx: f32, cy: f32, deg: f32) -> (i32, i32) {
    if deg.abs() < 0.05 {
        return (x.round() as i32, y.round() as i32);
    }
    let rad = deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let dx = x - cx;
    let dy = y - cy;
    let rx = cx + dx * cos_a - dy * sin_a;
    let ry = cy + dx * sin_a + dy * cos_a;
    (rx.round() as i32, ry.round() as i32)
}

fn apply_adaptive_contrast_cushion(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max_alpha: f32,
) {
    let (cw, ch) = canvas.dimensions();
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let rx = (w * 0.68).max(20.0);
    let ry = (h * 0.72).max(20.0);
    let x0 = (cx - rx).max(0.0) as i32;
    let x1 = (cx + rx).min(cw as f32) as i32;
    let y0 = (cy - ry).max(0.0) as i32;
    let y1 = (cy + ry).min(ch as f32) as i32;

    for py in y0..y1 {
        for px in x0..x1 {
            let dx = (px as f32 - cx) / rx;
            let dy = (py as f32 - cy) / ry;
            let d = (dx * dx + dy * dy).sqrt();
            if d < 1.0 {
                let fall = (1.0 - d).powi(2);
                blend_pixel(canvas, px, py, [6, 9, 15], fall * max_alpha);
            }
        }
    }
}

pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    let lin = |v: u8| -> f32 {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

pub fn contrast_ratio_rgb(a: [u8; 3], b: [u8; 3]) -> f32 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn compute_region_contrast_ratio(
    canvas: &RgbaImage,
    fg_rgb: [u8; 3],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> f32 {
    let (cw, ch) = canvas.dimensions();
    let x0 = x.clamp(0, cw as i32 - 1) as u32;
    let y0 = y.clamp(0, ch as i32 - 1) as u32;
    let x1 = (x + w.max(4)).clamp(1, cw as i32) as u32;
    let y1 = (y + h.max(4)).clamp(1, ch as i32) as u32;

    let mut lum_sum = 0.0f32;
    let mut n = 0u32;
    let step = 4u32;
    let mut py = y0;
    while py < y1 {
        let mut px = x0;
        while px < x1 {
            let p = canvas.get_pixel(px, py);
            lum_sum += relative_luminance([p[0], p[1], p[2]]);
            n += 1;
            px += step;
        }
        py += step;
    }
    let bg_l = if n > 0 { lum_sum / n as f32 } else { 0.1 };
    let fg_l = relative_luminance(fg_rgb);
    let (hi, lo) = if fg_l >= bg_l { (fg_l, bg_l) } else { (bg_l, fg_l) };
    (hi + 0.05) / (lo + 0.05)
}
