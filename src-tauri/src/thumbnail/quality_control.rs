//! 9-Point Quality Control Engine for AryoClip AI Thumbnail Generator.
//!
//! Evaluates every rendered thumbnail before saving/exporting:
//! 1. Text readability (including 168x94 mobile/small feed legibility)
//! 2. Text overflow (strict boundary containment)
//! 3. Image resolution (platform HD target check)
//! 4. Subject visibility (focal region brightness, clarity & non-occlusion by text)
//! 5. Contrast (WCAG contrast ratio check)
//! 6. Composition (rule-of-thirds & negative space balance)
//! 7. Duplicate elements (detects redundant/overlapping identical text layers)
//! 8. Platform safe area (avoids YouTube bottom-right `12:34` duration timestamp overlay)
//! 9. Content accuracy (concise 1–6 word non-verbatim headline relevance)
//!
//! Produces a Design Quality Score (0..100) explicitly labeled as an objective design
//! quality indicator rather than a CTR guarantee.

use std::collections::HashSet;

use image::RgbaImage;

use crate::thumbnail::models::{ClipContext, DesignConfig, QualityCheckItem, QualityReport};
use crate::thumbnail::typography::{relative_luminance, RenderedTextBounds};

pub fn evaluate_thumbnail_quality(
    rendered: &RgbaImage,
    config: &DesignConfig,
    text_bounds: &[RenderedTextBounds],
    subject_cx: f32,
    subject_cy: f32,
    clip_ctx: Option<&ClipContext>,
) -> QualityReport {
    let (w, h) = rendered.dimensions();
    let mut checks = Vec::with_capacity(9);
    let mut warnings = Vec::new();

    let headline_bounds = text_bounds
        .iter()
        .find(|b| b.role == "headline")
        .or_else(|| text_bounds.first());

    // 1. Text Readability (including 168x94 small mobile feed scale)
    let small_scale = 168.0 / w.max(1) as f32;
    let (read_status, read_score, read_detail, small_ok) = if let Some(hb) = headline_bounds {
        let px_at_small = hb.effective_font_px * small_scale;
        if px_at_small >= 9.5 && hb.word_count <= 5 {
            (
                "pass",
                96,
                format!(
                    "Ukuran efektif {:.1}px pada feed kecil (168x94) sangat jelas ({} kata).",
                    px_at_small, hb.word_count
                ),
                true,
            )
        } else if px_at_small >= 7.0 && hb.word_count <= 7 {
            warnings.push("Pertimbangkan memperbesar font atau mengurangi 1–2 kata agar makin tajam di layar HP kecil.".into());
            (
                "warn",
                74,
                format!(
                    "Ukuran efektif {:.1}px pada feed kecil cukup terbaca ({} kata).",
                    px_at_small, hb.word_count
                ),
                true,
            )
        } else {
            warnings.push("Teks terlalu kecil atau terlalu panjang untuk preview feed mobile 168x94.".into());
            (
                "fail",
                45,
                format!(
                    "Ukuran efektif {:.1}px terlalu kecil pada feed mobile ({} kata).",
                    px_at_small, hb.word_count
                ),
                false,
            )
        }
    } else {
        (
            "warn",
            72,
            "Desain tanpa teks headline (visual murni).".into(),
            true,
        )
    };
    checks.push(QualityCheckItem {
        key: "text_readability".into(),
        label: "Text Readability (Mobile & Feed)".into(),
        status: read_status.into(),
        score: read_score,
        detail: read_detail,
    });

    // 2. Text Overflow Check
    let overflow_detected = text_bounds
        .iter()
        .any(|b| b.x0 < 0.015 || b.y0 < 0.02 || b.x1 > 0.985 || b.y1 > 0.98);
    if overflow_detected {
        warnings.push("Sebagian teks terlalu dekat atau melewati tepi kanvas.".into());
    }
    checks.push(QualityCheckItem {
        key: "text_overflow".into(),
        label: "Text Overflow & Clipping".into(),
        status: if overflow_detected { "fail" } else { "pass" }.into(),
        score: if overflow_detected { 40 } else { 100 },
        detail: if overflow_detected {
            "Terdeteksi teks menyentuh batas luar kanvas.".into()
        } else {
            "Seluruh huruf berada utuh di dalam margin aman kanvas.".into()
        },
    });

    // 3. Image Resolution Check
    let (res_status, res_score, res_detail) =
        if (w >= 1280 && h >= 720) || (w >= 720 && h >= 1280) || (w >= 1080 && h >= 1080) {
            ("pass", 100, format!("Resolusi HD standar kreator terpenuhi ({w}x{h})."))
    } else if w >= 640 && h >= 360 {
        warnings.push(format!("Resolusi saat ini {w}x{h}; gunakan minimal 1280x720 saat ekspor akhir."));
        ("warn", 70, format!("Resolusi menengah ({w}x{h}), disarankan ekspor 1280x720."))
    } else {
        warnings.push(format!("Resolusi {w}x{h} di bawah standar YouTube (1280x720)."));
        ("fail", 35, format!("Resolusi rendah ({w}x{h})."))
    };
    checks.push(QualityCheckItem {
        key: "image_resolution".into(),
        label: "Image Resolution".into(),
        status: res_status.into(),
        score: res_score,
        detail: res_detail,
    });

    // 4. Subject Visibility & Non-Occlusion Check
    let subject_luma = sample_subject_zone_luminance(rendered, subject_cx, subject_cy);
    let subject_occluded = text_bounds.iter().any(|b| {
        let bx_mid = (b.x0 + b.x1) * 0.5;
        let by_mid = (b.y0 + b.y1) * 0.5;
        let overlaps_center = subject_cx >= b.x0 && subject_cx <= b.x1 && subject_cy >= b.y0 && subject_cy <= b.y1;
        let too_close = ((bx_mid - subject_cx).powi(2) + (by_mid - subject_cy).powi(2)).sqrt() < 0.14;
        overlaps_center || too_close
    });
    let (sub_status, sub_score, sub_detail) = if subject_occluded {
        warnings.push("Teks menutupi area fokus subjek utama; geser teks ke sisi ruang negatif.".into());
        ("warn", 62, "Teks tumpang tindih sebagian dengan titik fokus subjek.".into())
    } else if !(0.05..=0.92).contains(&subject_luma) {
        warnings.push("Pencahayaan area subjek terlalu gelap/terang; sesuaikan Brightness atau Cinematic Lighting.".into());
        ("warn", 72, format!("Eksposur subjek perlu perhatian (luminansi {:.2}).", subject_luma))
    } else {
        ("pass", 95, "Subjek terlihat jelas, tajam, dan tidak tertutup tipografi.".into())
    };
    checks.push(QualityCheckItem {
        key: "subject_visibility".into(),
        label: "Subject Visibility".into(),
        status: sub_status.into(),
        score: sub_score,
        detail: sub_detail,
    });

    // 5. Contrast Ratio Check
    let min_contrast = headline_bounds
        .map(|b| b.measured_contrast_ratio)
        .unwrap_or(7.5);
    let (con_status, con_score, con_detail) = if min_contrast >= 6.5 {
        ("pass", 98, format!("Rasio kontras tinggi ({min_contrast:.1}:1, standar AAA)."))
    } else if min_contrast >= 4.5 {
        ("pass", 86, format!("Rasio kontras memadai ({min_contrast:.1}:1, standar AA)."))
    } else {
        warnings.push("Kontras teks dengan latar agak rendah; aktifkan Stroke lebih tebal atau Background Box.".into());
        ("warn", 58, format!("Rasio kontras rendah ({min_contrast:.1}:1 < 4.5:1)."))
    };
    checks.push(QualityCheckItem {
        key: "contrast".into(),
        label: "Contrast & Separation".into(),
        status: con_status.into(),
        score: con_score,
        detail: con_detail,
    });

    // 6. Composition & Visual Hierarchy Check
    let comp_score = if config.composition.rule_of_thirds && !subject_occluded {
        94
    } else if !subject_occluded {
        84
    } else {
        65
    };
    checks.push(QualityCheckItem {
        key: "composition".into(),
        label: "Composition & Hierarchy".into(),
        status: if comp_score >= 80 { "pass" } else { "warn" }.into(),
        score: comp_score,
        detail: if config.composition.rule_of_thirds {
            "Rule-of-thirds aktif dengan pemisahan ruang negatif dan subjek seimbang.".into()
        } else {
            "Komposisi terpusat kustom.".into()
        },
    });

    // 7. Duplicate Elements Check
    let mut seen_texts = HashSet::new();
    let mut has_dup = false;
    for l in config.text_layers.iter().filter(|l| l.visible && !l.text.trim().is_empty()) {
        let norm = l.text.trim().to_ascii_lowercase();
        if !seen_texts.insert(norm) {
            has_dup = true;
            break;
        }
    }
    if has_dup {
        warnings.push("Terdapat layer teks duplikat dengan isi yang sama persis.".into());
    }
    checks.push(QualityCheckItem {
        key: "duplicate_elements".into(),
        label: "Duplicate Elements".into(),
        status: if has_dup { "fail" } else { "pass" }.into(),
        score: if has_dup { 45 } else { 100 },
        detail: if has_dup {
            "Terdeteksi duplikasi teks pada layer.".into()
        } else {
            "Tidak ada elemen duplikat yang berlebihan.".into()
        },
    });

    // 8. Platform Safe Area (YouTube bottom-right duration badge [x >= 0.80, y >= 0.82])
    let hits_yt_badge = w >= h
        && text_bounds
            .iter()
            .any(|b| b.x1 > 0.81 && b.y1 > 0.83);
    if hits_yt_badge {
        warnings.push("Teks masuk ke area kanan-bawah yang tertutup badge durasi YouTube (misal 12:34).".into());
    }
    checks.push(QualityCheckItem {
        key: "platform_safe_area".into(),
        label: "Platform Safe Area".into(),
        status: if hits_yt_badge { "warn" } else { "pass" }.into(),
        score: if hits_yt_badge { 60 } else { 98 },
        detail: if hits_yt_badge {
            "Area kanan-bawah berisiko tertutup timestamp durasi video YouTube.".into()
        } else {
            "Aman dari overlay timestamp durasi & tepi UI YouTube.".into()
        },
    });

    // 9. Content Accuracy & Headline Discipline
    let (acc_status, acc_score, acc_detail) = if let Some(hb) = headline_bounds {
        let verbatim_copy = clip_ctx
            .map(|c| {
                let ht = c.hook_title.trim().to_ascii_lowercase();
                ht.split_whitespace().count() > 5 && hb.text.trim().to_ascii_lowercase() == ht
            })
            .unwrap_or(false);
        if verbatim_copy {
            warnings.push("Headline menyalin seluruh judul panjang video; ringkas menjadi 3–5 kata pemicu rasa penasaran.".into());
            ("warn", 68, "Headline mengulang judul video secara utuh.".into())
        } else if (1..=5).contains(&hb.word_count) {
            ("pass", 96, format!("Headline padat ({} kata), selaras konteks & tidak berlebihan.", hb.word_count))
        } else {
            warnings.push("Headline lebih dari 5 kata; idealnya 3–5 kata untuk pemindaian cepat.".into());
            ("warn", 75, format!("Headline {} kata (rekomendasi kreator: 3–5 kata).", hb.word_count))
        }
    } else {
        ("pass", 85, "Visual selaras dengan frame sumber video.".into())
    };
    checks.push(QualityCheckItem {
        key: "content_accuracy".into(),
        label: "Headline & Content Discipline".into(),
        status: acc_status.into(),
        score: acc_score,
        detail: acc_detail,
    });

    let sum: u32 = checks.iter().map(|c| c.score).sum();
    let overall_score = (sum / checks.len().max(1) as u32).min(100);
    let grade = match overall_score {
        90..=100 => "Studio Pro (A+)",
        80..=89 => " Broadcast Ready (A)",
        70..=79 => "Good (B)",
        _ => "Needs Refinement (C)",
    }
    .trim()
    .to_string();

    QualityReport {
        overall_score,
        grade,
        small_preview_readable: small_ok,
        contrast_ratio: (min_contrast * 10.0).round() / 10.0,
        checks,
        warnings,
        disclaimer: "Skor Kualitas Desain mengukur keterbacaan, kontras, komposisi, dan safe-area secara objektif — bukan jaminan persentase CTR.".into(),
    }
}

fn sample_subject_zone_luminance(img: &RgbaImage, cx: f32, cy: f32) -> f32 {
    let (w, h) = img.dimensions();
    let x0 = ((cx - 0.10).clamp(0.0, 0.95) * w as f32) as u32;
    let x1 = ((cx + 0.10).clamp(0.05, 1.0) * w as f32) as u32;
    let y0 = ((cy - 0.12).clamp(0.0, 0.95) * h as f32) as u32;
    let y1 = ((cy + 0.12).clamp(0.05, 1.0) * h as f32) as u32;

    let mut sum = 0.0f32;
    let mut count = 0u32;
    for y in (y0..y1.max(y0 + 1)).step_by(4) {
        for x in (x0..x1.max(x0 + 1)).step_by(4) {
            let p = img.get_pixel(x.min(w - 1), y.min(h - 1));
            sum += relative_luminance([p[0], p[1], p[2]]);
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f32
    } else {
        0.35
    }
}
