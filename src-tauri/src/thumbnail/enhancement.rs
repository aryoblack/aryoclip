//! Studio Image Enhancement Engine for AryoClip Thumbnails.
//!
//! Implements:
//! - Auto color & levels correction
//! - Depth-of-field background blur with feathered subject focus mask
//! - Subject isolation clarity & selective unsharp-mask sharpening
//! - Contrast, brightness, saturation, warmth & split-tone color grading
//! - Cinematic directional rim/key spotlight lighting & optical vignette

use image::RgbaImage;

use crate::thumbnail::models::{ColorPalette, CompositionConfig, ImageEnhancementConfig};

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        [r, g, b]
    } else if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).unwrap_or(15) * 17;
        let g = u8::from_str_radix(&s[1..2], 16).unwrap_or(15) * 17;
        let b = u8::from_str_radix(&s[2..3], 16).unwrap_or(15) * 17;
        [r, g, b]
    } else {
        [255, 255, 255]
    }
}

/// Applies the full studio image enhancement pipeline to the base canvas image.
pub fn enhance_canvas_image(
    canvas: &mut RgbaImage,
    enh: &ImageEnhancementConfig,
    comp: &CompositionConfig,
    palette: &ColorPalette,
    subject_cx: f32,
    subject_cy: f32,
) {
    let (w, h) = canvas.dimensions();
    if w == 0 || h == 0 {
        return;
    }

    // 1. Optional gentle auto levels / white balance normalization
    if enh.auto_color_correct {
        apply_auto_levels(canvas);
    }

    // 2. Depth-of-Field background blur (protects subject focal region with smooth feather)
    if comp.depth_of_field_blur >= 0.8 {
        let radius = ((comp.depth_of_field_blur * (w as f32 / 1280.0)).round() as u32).clamp(1, 22);
        let blurred = box_blur_2pass(canvas, radius);
        let focus_r = comp.subject_focus_radius.clamp(0.15, 0.75);
        let aspect = w as f32 / h.max(1) as f32;

        for y in 0..h {
            let ny = y as f32 / h as f32;
            for x in 0..w {
                let nx = x as f32 / w as f32;
                let dx = (nx - subject_cx) * (aspect * 0.72);
                let dy = (ny - subject_cy) * 0.88;
                let dist = (dx * dx + dy * dy).sqrt();
                // Smoothstep from focus_r * 0.65 (0% blur) to focus_r * 1.45 (100% blur)
                let t = ((dist - focus_r * 0.65) / (focus_r * 0.85).max(0.05)).clamp(0.0, 1.0);
                let blend = t * t * (3.0 - 2.0 * t);
                if blend > 0.01 {
                    let orig = canvas.get_pixel(x, y);
                    let blr = blurred.get_pixel(x, y);
                    let r = orig[0] as f32 * (1.0 - blend) + blr[0] as f32 * blend;
                    let g = orig[1] as f32 * (1.0 - blend) + blr[1] as f32 * blend;
                    let b = orig[2] as f32 * (1.0 - blend) + blr[2] as f32 * blend;
                    canvas.put_pixel(x, y, image::Rgba([r as u8, g as u8, b as u8, 255]));
                }
            }
        }
    }

    // 3. Selective Unsharp Mask (sharpen + extra subject isolation micro-contrast)
    if enh.sharpen > 0.05 || enh.subject_isolation > 0.05 {
        let fine_blur = box_blur_2pass(canvas, 2);
        let focus_r = comp.subject_focus_radius.clamp(0.15, 0.75);
        let aspect = w as f32 / h.max(1) as f32;

        for y in 0..h {
            let ny = y as f32 / h as f32;
            for x in 0..w {
                let nx = x as f32 / w as f32;
                let dx = (nx - subject_cx) * (aspect * 0.72);
                let dy = (ny - subject_cy) * 0.88;
                let dist = (dx * dx + dy * dy).sqrt();
                let in_subject = (1.0 - (dist / (focus_r * 1.2)).clamp(0.0, 1.0)).powi(2);

                let amount = enh.sharpen * (0.45 + 0.75 * in_subject) + enh.subject_isolation * 0.55 * in_subject;
                if amount > 0.02 {
                    let p = canvas.get_pixel(x, y);
                    let b = fine_blur.get_pixel(x, y);
                    let r = (p[0] as f32 + (p[0] as f32 - b[0] as f32) * amount).clamp(0.0, 255.0) as u8;
                    let g = (p[1] as f32 + (p[1] as f32 - b[1] as f32) * amount).clamp(0.0, 255.0) as u8;
                    let bl = (p[2] as f32 + (p[2] as f32 - b[2] as f32) * amount).clamp(0.0, 255.0) as u8;
                    canvas.put_pixel(x, y, image::Rgba([r, g, bl, 255]));
                }
            }
        }
    }

    // 4. Per-pixel Color Grading, Contrast, Saturation, Warmth, Cinematic Spotlight & Vignette
    let shadow_tint = parse_hex_rgb(&palette.background_tint);
    let highlight_tint = parse_hex_rgb(&palette.accent_highlight);
    let grade_amt = (enh.color_grading * 0.22).clamp(0.0, 0.35);
    let contrast = enh.contrast.clamp(0.5, 2.0);
    let bright = enh.brightness.clamp(-0.4, 0.4);
    let sat = enh.saturation.clamp(0.0, 2.2);
    let warmth = enh.warmth.clamp(-1.0, 1.0);
    let cine_light = enh.cinematic_lighting.clamp(0.0, 1.0);
    let subject_iso = enh.subject_isolation.clamp(0.0, 1.0);
    let vig = enh.vignette.clamp(0.0, 1.0);
    let aspect = w as f32 / h.max(1) as f32;

    for y in 0..h {
        let ny = y as f32 / h as f32;
        for x in 0..w {
            let nx = x as f32 / w as f32;
            let p = canvas.get_pixel(x, y);
            let mut r = p[0] as f32 / 255.0;
            let mut g = p[1] as f32 / 255.0;
            let mut b = p[2] as f32 / 255.0;

            // Brightness & contrast around midpoint 0.5
            r = ((r - 0.5) * contrast + 0.5 + bright).clamp(0.0, 1.0);
            g = ((g - 0.5) * contrast + 0.5 + bright).clamp(0.0, 1.0);
            b = ((b - 0.5) * contrast + 0.5 + bright).clamp(0.0, 1.0);

            // Warmth shift
            r = (r + warmth * 0.055).clamp(0.0, 1.0);
            b = (b - warmth * 0.055).clamp(0.0, 1.0);

            // Saturation
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            r = (luma + (r - luma) * sat).clamp(0.0, 1.0);
            g = (luma + (g - luma) * sat).clamp(0.0, 1.0);
            b = (luma + (b - luma) * sat).clamp(0.0, 1.0);

            // Split-tone color grading (tint shadows toward background_tint, highlights subtly toward accent)
            if grade_amt > 0.005 {
                let sh_w = (1.0 - luma).powi(2) * grade_amt;
                let hi_w = luma.powi(2) * (grade_amt * 0.42);
                r = r * (1.0 - sh_w) + (shadow_tint[0] as f32 / 255.0) * sh_w;
                g = g * (1.0 - sh_w) + (shadow_tint[1] as f32 / 255.0) * sh_w;
                b = b * (1.0 - sh_w) + (shadow_tint[2] as f32 / 255.0) * sh_w;

                r = (r + (highlight_tint[0] as f32 / 255.0) * hi_w).clamp(0.0, 1.0);
                g = (g + (highlight_tint[1] as f32 / 255.0) * hi_w).clamp(0.0, 1.0);
                b = (b + (highlight_tint[2] as f32 / 255.0) * hi_w).clamp(0.0, 1.0);
            }

            // Cinematic key spotlight + background dim separation around subject
            let sdx = (nx - subject_cx) * (aspect * 0.65);
            let sdy = (ny - subject_cy) * 0.85;
            let sdist = (sdx * sdx + sdy * sdy).sqrt();
            if cine_light > 0.01 {
                let spot = (1.0 - (sdist / 0.58).clamp(0.0, 1.0)).powi(2);
                let boost = 1.0 + spot * cine_light * 0.18;
                let falloff = 1.0 - (1.0 - spot) * subject_iso * 0.22;
                r = (r * boost * falloff).clamp(0.0, 1.0);
                g = (g * boost * falloff).clamp(0.0, 1.0);
                b = (b * boost * falloff).clamp(0.0, 1.0);
            }

            // Optical vignette around outer edges
            if vig > 0.01 {
                let vx = (nx - 0.5) * 2.0;
                let vy = (ny - 0.5) * 2.0;
                let vr = ((vx * vx + vy * vy) * 0.5).sqrt();
                let v_atten = 1.0 - (vr.powf(2.2) * vig * 0.62).clamp(0.0, 0.80);
                r *= v_atten;
                g *= v_atten;
                b *= v_atten;
            }

            canvas.put_pixel(
                x,
                y,
                image::Rgba([
                    (r * 255.0).round().clamp(0.0, 255.0) as u8,
                    (g * 255.0).round().clamp(0.0, 255.0) as u8,
                    (b * 255.0).round().clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }
}

fn apply_auto_levels(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let mut hist = [0u32; 256];
    let step = 2u32;
    let mut samples = 0u32;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = img.get_pixel(x, y);
            let lum = ((77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8) as usize;
            hist[lum.min(255)] += 1;
            samples += 1;
            x += step;
        }
        y += step;
    }
    if samples < 64 {
        return;
    }
    let low_cut = (samples as f32 * 0.015) as u32;
    let high_cut = (samples as f32 * 0.985) as u32;
    let mut acc = 0u32;
    let mut lo = 0u8;
    let mut hi = 255u8;
    for (i, &c) in hist.iter().enumerate() {
        acc += c;
        if acc >= low_cut {
            lo = i as u8;
            break;
        }
    }
    acc = 0;
    for (i, &c) in hist.iter().enumerate() {
        acc += c;
        if acc >= high_cut {
            hi = i as u8;
            break;
        }
    }
    let span = (hi as f32 - lo as f32).max(1.0);
    // Only stretch if dynamic range is noticeably compressed (avoid harsh clipping on good frames)
    if span < 195.0 && span > 40.0 {
        let strength = 0.55f32;
        for p in img.pixels_mut() {
            for ch in 0..3 {
                let v = p[ch] as f32;
                let stretched = ((v - lo as f32) * 255.0 / span).clamp(0.0, 255.0);
                p[ch] = (v * (1.0 - strength) + stretched * strength) as u8;
            }
        }
    }
}

/// Fast 2-pass separable box blur approximating Gaussian blur in O(W*H) independent of radius.
pub fn box_blur_2pass(src: &RgbaImage, radius: u32) -> RgbaImage {
    if radius == 0 {
        return src.clone();
    }
    let pass1 = separable_box_blur(src, radius);
    separable_box_blur(&pass1, radius)
}

fn separable_box_blur(src: &RgbaImage, radius: u32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return src.clone();
    }
    let r = radius.min(w.saturating_sub(1).max(1)).min(h.saturating_sub(1).max(1)) as i32;
    let kernel = (2 * r + 1) as u32;
    let mut horiz = RgbaImage::new(w, h);

    // Horizontal pass
    for y in 0..h {
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        let mut sa = 0u32;
        for k in -r..=r {
            let xk = k.clamp(0, w as i32 - 1) as u32;
            let p = src.get_pixel(xk, y);
            sr += p[0] as u32;
            sg += p[1] as u32;
            sb += p[2] as u32;
            sa += p[3] as u32;
        }
        for x in 0..w {
            horiz.put_pixel(
                x,
                y,
                image::Rgba([
                    (sr / kernel) as u8,
                    (sg / kernel) as u8,
                    (sb / kernel) as u8,
                    (sa / kernel) as u8,
                ]),
            );
            let x_out = (x as i32 - r).clamp(0, w as i32 - 1) as u32;
            let x_in = (x as i32 + r + 1).clamp(0, w as i32 - 1) as u32;
            let p_out = src.get_pixel(x_out, y);
            let p_in = src.get_pixel(x_in, y);
            sr = sr + p_in[0] as u32 - p_out[0] as u32;
            sg = sg + p_in[1] as u32 - p_out[1] as u32;
            sb = sb + p_in[2] as u32 - p_out[2] as u32;
            sa = sa + p_in[3] as u32 - p_out[3] as u32;
        }
    }

    // Vertical pass
    let mut out = RgbaImage::new(w, h);
    for x in 0..w {
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        let mut sa = 0u32;
        for k in -r..=r {
            let yk = k.clamp(0, h as i32 - 1) as u32;
            let p = horiz.get_pixel(x, yk);
            sr += p[0] as u32;
            sg += p[1] as u32;
            sb += p[2] as u32;
            sa += p[3] as u32;
        }
        for y in 0..h {
            out.put_pixel(
                x,
                y,
                image::Rgba([
                    (sr / kernel) as u8,
                    (sg / kernel) as u8,
                    (sb / kernel) as u8,
                    (sa / kernel) as u8,
                ]),
            );
            let y_out = (y as i32 - r).clamp(0, h as i32 - 1) as u32;
            let y_in = (y as i32 + r + 1).clamp(0, h as i32 - 1) as u32;
            let p_out = horiz.get_pixel(x, y_out);
            let p_in = horiz.get_pixel(x, y_in);
            sr = sr + p_in[0] as u32 - p_out[0] as u32;
            sg = sg + p_in[1] as u32 - p_out[1] as u32;
            sb = sb + p_in[2] as u32 - p_out[2] as u32;
            sa = sa + p_in[3] as u32 - p_out[3] as u32;
        }
    }
    out
}
