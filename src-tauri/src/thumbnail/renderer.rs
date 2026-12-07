//! Unified Studio Thumbnail Renderer & Multi-Resolution Exporter.
//!
//! Orchestrates:
//! 1. Composition Engine base frame crop & rule-of-thirds placement
//! 2. Studio Image Enhancement Engine (DoF blur, sharpen, split-tone grading, spotlight, vignette)
//! 3. Negative space directional scrim
//! 4. Z-index ordered rendering of `ImageLayer`s, `ShapeLayer`s, and `TextLayer`s
//! 5. Canvas border framing
//! 6. 9-point Quality Control evaluation
//! 7. High-quality JPG / PNG export at `1280x720` (default) or custom resolutions without touching source video.

use std::fs;
use std::path::Path;

use base64::Engine as _;
use image::{DynamicImage, RgbaImage};

use crate::thumbnail::composition::{
    apply_negative_space_scrim, compose_base_frame, render_canvas_border, render_image_layer,
    render_shape_layer,
};
use crate::thumbnail::enhancement::enhance_canvas_image;
use crate::thumbnail::models::{ClipContext, DesignConfig, QualityReport};
use crate::thumbnail::quality_control::evaluate_thumbnail_quality;
use crate::thumbnail::typography::{render_text_layer, FontRegistry, RenderedTextBounds};
use crate::thumbnail::ThumbnailResult;

pub struct RenderedThumbnailOutput {
    pub image: RgbaImage,
    pub quality_report: QualityReport,
    pub text_bounds: Vec<RenderedTextBounds>,
}

#[derive(Clone, Copy)]
enum LayerRef {
    Image(usize, i32),
    Shape(usize, i32),
    Text(usize, i32),
}

impl LayerRef {
    fn z(&self) -> i32 {
        match *self {
            Self::Image(_, z) | Self::Shape(_, z) | Self::Text(_, z) => z,
        }
    }
}

/// Renders a complete `DesignConfig` at the requested `(target_w, target_h)` resolution.
pub fn render_thumbnail(
    config: &DesignConfig,
    target_w: u32,
    target_h: u32,
    fonts: &FontRegistry,
    clip_ctx: Option<&ClipContext>,
) -> ThumbnailResult<RenderedThumbnailOutput> {
    let w = target_w.clamp(320, 4096);
    let h = target_h.clamp(180, 4096);

    // 1. Base frame composition & rule-of-thirds subject placement
    let (mut canvas, subject_cx, subject_cy) = compose_base_frame(
        &config.background_image_path,
        w,
        h,
        &config.composition,
        &config.palette,
        &config.background_mode,
    );

    // 2. Studio image enhancement (DoF blur, sharpen, split-tone grade, spotlight, vignette)
    enhance_canvas_image(
        &mut canvas,
        &config.enhancement,
        &config.composition,
        &config.palette,
        subject_cx,
        subject_cy,
    );

    // 3. Foreground/background directional negative-space scrim
    apply_negative_space_scrim(&mut canvas, &config.composition, &config.palette);

    // 4. Sort and render all overlay layers by z_index ascending
    let mut order: Vec<LayerRef> = Vec::with_capacity(
        config.image_layers.len() + config.shape_layers.len() + config.text_layers.len(),
    );
    for (i, l) in config.image_layers.iter().enumerate() {
        order.push(LayerRef::Image(i, l.z_index));
    }
    for (i, l) in config.shape_layers.iter().enumerate() {
        order.push(LayerRef::Shape(i, l.z_index));
    }
    for (i, l) in config.text_layers.iter().enumerate() {
        order.push(LayerRef::Text(i, l.z_index));
    }
    order.sort_by_key(|item| item.z());

    let mut text_bounds = Vec::new();
    for item in order {
        match item {
            LayerRef::Image(idx, _) => {
                render_image_layer(&mut canvas, &config.image_layers[idx]);
            }
            LayerRef::Shape(idx, _) => {
                render_shape_layer(&mut canvas, &config.shape_layers[idx]);
            }
            LayerRef::Text(idx, _) => {
                if let Some(bounds) = render_text_layer(&mut canvas, &config.text_layers[idx], fonts)
                {
                    text_bounds.push(bounds);
                }
            }
        }
    }

    // 5. Optional crisp studio border
    if config.composition.border_px > 0 {
        render_canvas_border(
            &mut canvas,
            config.composition.border_px,
            &config.palette.accent_highlight,
        );
    }

    // 6. Run 9-point Quality Control evaluation
    let effective_sub_cx = config
        .image_layers
        .iter()
        .find(|l| l.visible && l.role == "subject")
        .map(|l| l.x + l.width * 0.5)
        .unwrap_or(subject_cx);
    let effective_sub_cy = config
        .image_layers
        .iter()
        .find(|l| l.visible && l.role == "subject")
        .map(|l| l.y + l.height * 0.45)
        .unwrap_or(subject_cy);

    let quality_report = evaluate_thumbnail_quality(
        &canvas,
        config,
        &text_bounds,
        effective_sub_cx,
        effective_sub_cy,
        clip_ctx,
    );

    Ok(RenderedThumbnailOutput {
        image: canvas,
        quality_report,
        text_bounds,
    })
}

/// Saves an `RgbaImage` to disk as high-quality JPEG or PNG.
pub fn save_rendered_image(
    rgba: &RgbaImage,
    out_path: &Path,
    format: &str,
    jpeg_quality: u8,
) -> ThumbnailResult<u64> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let fmt = format.trim().to_ascii_lowercase();
    if fmt == "png" || out_path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("png")).unwrap_or(false) {
        DynamicImage::ImageRgba8(rgba.clone()).save_with_format(out_path, image::ImageFormat::Png)?;
    } else {
        let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
        let mut file = fs::File::create(out_path)?;
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut file,
            jpeg_quality.clamp(70, 100),
        );
        enc.encode_image(&rgb)?;
    }
    let meta = fs::metadata(out_path)?;
    Ok(meta.len())
}

/// Encodes an `RgbaImage` directly to a JPEG base64 Data URL for zero-latency UI canvas updates.
pub fn encode_rgba_to_data_url(rgba: &RgbaImage, quality: u8) -> ThumbnailResult<String> {
    let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(70, 98));
    enc.encode_image(&rgb)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(format!("data:image/jpeg;base64,{b64}"))
}
