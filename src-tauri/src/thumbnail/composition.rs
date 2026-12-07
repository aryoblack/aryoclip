//! Composition Engine for AryoClip AI Thumbnail Generator.
//!
//! Handles:
//! - Rule-of-thirds smart subject framing & crop positioning
//! - Negative space directional studio scrims for foreground/background separation
//! - Custom image/subject layers with crop, rounded corners, drop shadow, and rim glow
//! - Procedural studio shapes & decorative elements (`accent_bar`, `rect`, `pill`, `circle`,
//!   `glow_orb`, `arrow`, `corner_frame`, `diagonal_slash`, canvas border frame)

use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbaImage};

use crate::thumbnail::enhancement::parse_hex_rgb;
use crate::thumbnail::frame_extractor::generate_procedural_studio_plate;
use crate::thumbnail::models::{
    ColorPalette, CompositionConfig, ImageLayer, ShapeLayer, SubjectSide,
};

/// Reframes and crops the source image onto `(canvas_w, canvas_h)` so the subject focal point
/// lands cleanly on the target Rule-of-Thirds anchor while leaving clean negative space.
/// Returns `(canvas_rgba, mapped_subject_cx, mapped_subject_cy)`.
pub fn compose_base_frame(
    source_path: &str,
    canvas_w: u32,
    canvas_h: u32,
    comp: &CompositionConfig,
    palette: &ColorPalette,
    background_mode: &str,
) -> (RgbaImage, f32, f32) {
    if background_mode == "solid_gradient" {
        return (
            render_solid_gradient_plate(canvas_w, canvas_h, palette),
            0.66,
            0.45,
        );
    }

    let src_img = if !source_path.trim().is_empty() && Path::new(source_path).is_file() {
        image::open(source_path).unwrap_or_else(|_| generate_procedural_studio_plate(canvas_w, canvas_h))
    } else {
        generate_procedural_studio_plate(canvas_w, canvas_h)
    };

    let (sw, sh) = src_img.dimensions();
    if sw == 0 || sh == 0 {
        return (
            generate_procedural_studio_plate(canvas_w, canvas_h).to_rgba8(),
            0.66,
            0.45,
        );
    }

    let target_aspect = canvas_w as f32 / canvas_h.max(1) as f32;
    let zoom = comp.subject_scale.clamp(1.0, 2.4);

    // Compute largest 16:9 (or target aspect) crop window inside source, then divide by zoom
    let (base_cw, base_ch) = if (sw as f32 / sh as f32) > target_aspect {
        let ch = sh as f32;
        let cw = ch * target_aspect;
        (cw, ch)
    } else {
        let cw = sw as f32;
        let ch = cw / target_aspect;
        (cw, ch)
    };

    let crop_w = (base_cw / zoom).clamp(64.0, sw as f32);
    let crop_h = (base_ch / zoom).clamp(64.0, sh as f32);

    // Desired normalized X position on the final canvas for the subject focal point
    let desired_canvas_x = if comp.rule_of_thirds {
        match comp.subject_side {
            SubjectSide::LeftThird => 0.30,
            SubjectSide::RightThird => 0.69,
            SubjectSide::CenterFocus => 0.50,
            SubjectSide::SplitFrame => 0.72,
        }
    } else {
        0.50
    };
    let desired_canvas_y = 0.40f32;

    let fx_px = comp.focal_x.clamp(0.05, 0.95) * sw as f32;
    let fy_px = comp.focal_y.clamp(0.05, 0.95) * sh as f32;

    let mut crop_x = fx_px - desired_canvas_x * crop_w - comp.pan_x * crop_w;
    let mut crop_y = fy_px - desired_canvas_y * crop_h - comp.pan_y * crop_h;

    crop_x = crop_x.clamp(0.0, (sw as f32 - crop_w).max(0.0));
    crop_y = crop_y.clamp(0.0, (sh as f32 - crop_h).max(0.0));

    let mapped_cx = ((fx_px - crop_x) / crop_w).clamp(0.08, 0.92);
    let mapped_cy = ((fy_px - crop_y) / crop_h).clamp(0.08, 0.92);

    let cropped = src_img.crop_imm(
        crop_x.round() as u32,
        crop_y.round() as u32,
        crop_w.round().max(1.0) as u32,
        crop_h.round().max(1.0) as u32,
    );
    let resized = cropped.resize_exact(canvas_w, canvas_h, FilterType::CatmullRom);
    (resized.to_rgba8(), mapped_cx, mapped_cy)
}

fn render_solid_gradient_plate(w: u32, h: u32, palette: &ColorPalette) -> RgbaImage {
    let bg = parse_hex_rgb(&palette.background_tint);
    let ac = parse_hex_rgb(&palette.secondary_accent);
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let glow = ((1.0 - ((nx - 0.72).powi(2) + (ny - 0.38).powi(2)).sqrt() * 1.4).max(0.0)).powi(2);
            let r = (bg[0] as f32 * (1.0 - glow * 0.45) + ac[0] as f32 * (glow * 0.45)).clamp(0.0, 255.0) as u8;
            let g = (bg[1] as f32 * (1.0 - glow * 0.45) + ac[1] as f32 * (glow * 0.45)).clamp(0.0, 255.0) as u8;
            let b = (bg[2] as f32 * (1.0 - glow * 0.45) + ac[2] as f32 * (glow * 0.45)).clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    img
}

/// Applies directional negative-space scrim so foreground typography achieves studio separation.
pub fn apply_negative_space_scrim(
    canvas: &mut RgbaImage,
    comp: &CompositionConfig,
    palette: &ColorPalette,
) {
    let strength = comp.negative_space_scrim.clamp(0.0, 0.96);
    if strength <= 0.01 {
        return;
    }
    let (w, h) = canvas.dimensions();
    let tint = parse_hex_rgb(&palette.background_tint);
    let dir = comp.scrim_direction.trim().to_ascii_lowercase();

    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let raw_t = match dir.as_str() {
                "right" => ((nx - 0.26) / 0.62).clamp(0.0, 1.0),
                "bottom" => ((ny - 0.34) / 0.60).clamp(0.0, 1.0),
                "radial" => {
                    let d = ((nx - 0.5).powi(2) + (ny - 0.5).powi(2)).sqrt() * 1.5;
                    d.clamp(0.0, 1.0)
                }
                _ => ((0.74 - nx) / 0.62).clamp(0.0, 1.0), // "left"
            };
            // Smooth cubic falloff
            let alpha = (raw_t * raw_t * (3.0 - 2.0 * raw_t) * strength).clamp(0.0, 0.94);
            if alpha > 0.004 {
                let p = canvas.get_pixel(x, y);
                let r = p[0] as f32 * (1.0 - alpha) + (tint[0] as f32 * 0.55) * alpha;
                let g = p[1] as f32 * (1.0 - alpha) + (tint[1] as f32 * 0.55) * alpha;
                let b = p[2] as f32 * (1.0 - alpha) + (tint[2] as f32 * 0.55) * alpha;
                canvas.put_pixel(x, y, image::Rgba([r as u8, g as u8, b as u8, 255]));
            }
        }
    }
}

/// Composites a custom uploaded subject/overlay image layer with crop, rim glow, drop shadow & rounded corners.
pub fn render_image_layer(canvas: &mut RgbaImage, layer: &ImageLayer) {
    if !layer.visible || layer.opacity <= 0.01 || layer.image_path.trim().is_empty() {
        return;
    }
    let p = Path::new(&layer.image_path);
    if !p.is_file() {
        return;
    }
    let Ok(src) = image::open(p) else {
        return;
    };
    let (cw, ch) = canvas.dimensions();
    let dst_w = ((layer.width.clamp(0.04, 1.5)) * cw as f32).round().max(4.0) as u32;
    let dst_h = ((layer.height.clamp(0.04, 1.5)) * ch as f32).round().max(4.0) as u32;
    let dst_x = (layer.x * cw as f32).round() as i32;
    let dst_y = (layer.y * ch as f32).round() as i32;

    let (sw, sh) = src.dimensions();
    let cx = (layer.crop_x.clamp(0.0, 0.95) * sw as f32) as u32;
    let cy = (layer.crop_y.clamp(0.0, 0.95) * sh as f32) as u32;
    let crw = (layer.crop_w.clamp(0.05, 1.0) * sw as f32).min((sw - cx) as f32).max(1.0) as u32;
    let crh = (layer.crop_h.clamp(0.05, 1.0) * sh as f32).min((sh - cy) as f32).max(1.0) as u32;

    let cropped: DynamicImage = src.crop_imm(cx, cy, crw, crh);
    let scaled = cropped.resize_exact(dst_w, dst_h, FilterType::Lanczos3).to_rgba8();

    // Optional subtle rim glow behind the image layer
    if layer.rim_glow_intensity > 0.02 {
        let glow_rgb = parse_hex_rgb(&layer.rim_glow_color);
        let gx_c = dst_x as f32 + dst_w as f32 * 0.5;
        let gy_c = dst_y as f32 + dst_h as f32 * 0.5;
        let rx = dst_w as f32 * 0.65;
        let ry = dst_h as f32 * 0.65;
        let x0 = (gx_c - rx).max(0.0) as u32;
        let x1 = (gx_c + rx).min(cw as f32) as u32;
        let y0 = (gy_c - ry).max(0.0) as u32;
        let y1 = (gy_c + ry).min(ch as f32) as u32;
        for py in y0..y1 {
            for px in x0..x1 {
                let d = (((px as f32 - gx_c) / rx.max(1.0)).powi(2)
                    + ((py as f32 - gy_c) / ry.max(1.0)).powi(2))
                .sqrt();
                if d < 1.0 {
                    let a = (1.0 - d).powi(2) * layer.rim_glow_intensity * 0.45;
                    blend_pixel(canvas, px as i32, py as i32, glow_rgb, a);
                }
            }
        }
    }

    let radius_px = layer.border_radius.max(0.0) * (cw as f32 / 1280.0);
    for ly in 0..dst_h {
        for lx in 0..dst_w {
            let sp = scaled.get_pixel(lx, ly);
            if sp[3] == 0 {
                continue;
            }
            let corner_alpha = rounded_rect_coverage(lx as f32, ly as f32, dst_w as f32, dst_h as f32, radius_px);
            let a = (sp[3] as f32 / 255.0) * layer.opacity.clamp(0.0, 1.0) * corner_alpha;
            if a > 0.004 {
                blend_pixel(canvas, dst_x + lx as i32, dst_y + ly as i32, [sp[0], sp[1], sp[2]], a);
            }
        }
    }
}

/// Renders procedural shapes & decorative studio accents.
pub fn render_shape_layer(canvas: &mut RgbaImage, shape: &ShapeLayer) {
    if !shape.visible || shape.opacity <= 0.01 {
        return;
    }
    let (cw, ch) = canvas.dimensions();
    let c1 = parse_hex_rgb(&shape.color);
    let c2 = parse_hex_rgb(&shape.secondary_color);
    let x = shape.x * cw as f32;
    let y = shape.y * ch as f32;
    let w = (shape.width * cw as f32).max(2.0);
    let h = (shape.height * ch as f32).max(2.0);
    let op = shape.opacity.clamp(0.0, 1.0);

    match shape.shape_type.as_str() {
        "glow_orb" => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let rx = (w * 0.5).max(4.0);
            let ry = (h * 0.5).max(4.0);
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
                        let col = lerp_rgb(c1, c2, d);
                        blend_screen_pixel(canvas, px, py, col, fall * op);
                    }
                }
            }
        }
        "circle" => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let r = w.min(h) * 0.5;
            let x0 = (cx - r - 2.0).max(0.0) as i32;
            let x1 = (cx + r + 2.0).min(cw as f32) as i32;
            let y0 = (cy - r - 2.0).max(0.0) as i32;
            let y1 = (cy + r + 2.0).min(ch as f32) as i32;
            for py in y0..y1 {
                for px in x0..x1 {
                    let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                    let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let t = ((py as f32 - y) / h.max(1.0)).clamp(0.0, 1.0);
                        blend_pixel(canvas, px, py, lerp_rgb(c1, c2, t), cov * op);
                    }
                }
            }
        }
        "corner_frame" => {
            let thick = (shape.stroke_width.max(2.0) * (cw as f32 / 1280.0)).round().max(2.0) as i32;
            let arm = (w.min(h) * 0.09).max(20.0) as i32;
            let ix0 = x.round() as i32;
            let iy0 = y.round() as i32;
            let ix1 = (x + w).round() as i32;
            let iy1 = (y + h).round() as i32;
            // Top-left
            fill_rect(canvas, ix0, iy0, arm, thick, c1, op);
            fill_rect(canvas, ix0, iy0, thick, arm, c1, op);
            // Top-right
            fill_rect(canvas, ix1 - arm, iy0, arm, thick, c1, op);
            fill_rect(canvas, ix1 - thick, iy0, thick, arm, c1, op);
            // Bottom-left
            fill_rect(canvas, ix0, iy1 - thick, arm, thick, c2, op);
            fill_rect(canvas, ix0, iy1 - arm, thick, arm, c2, op);
            // Bottom-right
            fill_rect(canvas, ix1 - arm, iy1 - thick, arm, thick, c2, op);
            fill_rect(canvas, ix1 - thick, iy1 - arm, thick, arm, c2, op);
        }
        "diagonal_slash" => {
            let angle_rad = shape.rotation_deg.to_radians();
            let shear = angle_rad.tan();
            let y0 = y.max(0.0) as i32;
            let y1 = (y + h).min(ch as f32) as i32;
            let cy_mid = y + h * 0.5;
            for py in y0..y1 {
                let shift = (py as f32 - cy_mid) * shear;
                let sx0 = (x + shift).round() as i32;
                let sx1 = (x + w + shift).round() as i32;
                let t = ((py as f32 - y) / h.max(1.0)).clamp(0.0, 1.0);
                let col = lerp_rgb(c1, c2, t);
                for px in sx0..sx1 {
                    blend_pixel(canvas, px, py, col, op);
                }
            }
        }
        "arrow" => {
            draw_callout_arrow(canvas, x, y, w, h, shape.rotation_deg, c1, c2, op);
        }
        "pill" => {
            draw_rounded_gradient_rect(canvas, x, y, w, h, h * 0.5, c1, c2, op);
        }
        _ => {
            // "accent_bar" | "rect"
            let rad = if shape.shape_type == "accent_bar" {
                h.min(w) * 0.45
            } else {
                8.0 * (cw as f32 / 1280.0)
            };
            draw_rounded_gradient_rect(canvas, x, y, w, h, rad, c1, c2, op);
        }
    }
}

pub fn render_canvas_border(canvas: &mut RgbaImage, border_px: u32, color_hex: &str) {
    if border_px == 0 {
        return;
    }
    let (cw, ch) = canvas.dimensions();
    let t = ((border_px as f32 * (cw as f32 / 1280.0)).round() as i32).max(2);
    let col = parse_hex_rgb(color_hex);
    fill_rect(canvas, 0, 0, cw as i32, t, col, 0.92);
    fill_rect(canvas, 0, ch as i32 - t, cw as i32, t, col, 0.92);
    fill_rect(canvas, 0, t, t, ch as i32 - 2 * t, col, 0.92);
    fill_rect(canvas, cw as i32 - t, t, t, ch as i32 - 2 * t, col, 0.92);
}

pub fn draw_rounded_gradient_rect(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    c1: [u8; 3],
    c2: [u8; 3],
    opacity: f32,
) {
    let (cw, ch) = canvas.dimensions();
    let x0 = x.floor().max(0.0) as i32;
    let y0 = y.floor().max(0.0) as i32;
    let x1 = (x + w).ceil().min(cw as f32) as i32;
    let y1 = (y + h).ceil().min(ch as f32) as i32;
    let r = radius.clamp(0.0, w.min(h) * 0.5);

    for py in y0..y1 {
        let ly = py as f32 - y;
        for px in x0..x1 {
            let lx = px as f32 - x;
            let cov = rounded_rect_coverage(lx, ly, w, h, r);
            if cov > 0.01 {
                let t = ((lx / w.max(1.0)) * 0.65 + (ly / h.max(1.0)) * 0.35).clamp(0.0, 1.0);
                blend_pixel(canvas, px, py, lerp_rgb(c1, c2, t), cov * opacity);
            }
        }
    }
}

fn draw_callout_arrow(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rotation_deg: f32,
    fill_col: [u8; 3],
    outline_col: [u8; 3],
    opacity: f32,
) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let cos_a = (-rotation_deg).to_radians().cos();
    let sin_a = (-rotation_deg).to_radians().sin();
    let pad = w.max(h) * 0.35;
    let (cw, ch) = canvas.dimensions();
    let x0 = (x - pad).max(0.0) as i32;
    let x1 = (x + w + pad).min(cw as f32) as i32;
    let y0 = (y - pad).max(0.0) as i32;
    let y1 = (y + h + pad).min(ch as f32) as i32;

    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 - cx;
            let dy = py as f32 - cy;
            // Normalized local coordinates [-0.5..0.5] pointing left-toward-subject or right
            let u = (dx * cos_a - dy * sin_a) / w.max(1.0);
            let v = (dx * sin_a + dy * cos_a) / h.max(1.0);

            // Bold arrow pointing left (-X) toward focal subject: head on [-0.48..0.05], shaft on [0.0..0.48]
            let in_head = u >= -0.48 && u <= 0.05 && v.abs() <= (u + 0.48) * 0.85;
            let in_shaft = u >= -0.02 && u <= 0.46 && v.abs() <= 0.16;
            let in_outline_head = u >= -0.53 && u <= 0.09 && v.abs() <= (u + 0.53) * 0.90;
            let in_outline_shaft = u >= -0.05 && u <= 0.50 && v.abs() <= 0.21;

            if in_head || in_shaft {
                blend_pixel(canvas, px, py, fill_col, opacity);
            } else if in_outline_head || in_outline_shaft {
                blend_pixel(canvas, px, py, outline_col, opacity * 0.9);
            }
        }
    }
}

fn fill_rect(canvas: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: [u8; 3], op: f32) {
    let (cw, ch) = canvas.dimensions();
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(cw as i32);
    let y1 = (y + h).min(ch as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            blend_pixel(canvas, px, py, col, op);
        }
    }
}

fn rounded_rect_coverage(lx: f32, ly: f32, w: f32, h: f32, r: f32) -> f32 {
    if r <= 0.5 {
        return if lx >= 0.0 && lx <= w && ly >= 0.0 && ly <= h {
            1.0
        } else {
            0.0
        };
    }
    let qx = (lx - w * 0.5).abs() - (w * 0.5 - r);
    let qy = (ly - h * 0.5).abs() - (h * 0.5 - r);
    let dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - dist).clamp(0.0, 1.0)
}

pub fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 * (1.0 - t) + b[0] as f32 * t) as u8,
        (a[1] as f32 * (1.0 - t) + b[1] as f32 * t) as u8,
        (a[2] as f32 * (1.0 - t) + b[2] as f32 * t) as u8,
    ]
}

#[inline]
pub fn blend_pixel(canvas: &mut RgbaImage, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    let (w, h) = canvas.dimensions();
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let p = canvas.get_pixel_mut(x as u32, y as u32);
    p[0] = (p[0] as f32 * (1.0 - a) + rgb[0] as f32 * a) as u8;
    p[1] = (p[1] as f32 * (1.0 - a) + rgb[1] as f32 * a) as u8;
    p[2] = (p[2] as f32 * (1.0 - a) + rgb[2] as f32 * a) as u8;
    p[3] = 255;
}

#[inline]
fn blend_screen_pixel(canvas: &mut RgbaImage, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    let (w, h) = canvas.dimensions();
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let p = canvas.get_pixel_mut(x as u32, y as u32);
    for c in 0..3 {
        let base = p[c] as f32 / 255.0;
        let top = (rgb[c] as f32 / 255.0) * a;
        let scr = 1.0 - (1.0 - base) * (1.0 - top);
        p[c] = (scr * 255.0).clamp(0.0, 255.0) as u8;
    }
}
