use std::time::Duration;

use serde_json::{json, Value};

use crate::background_generator::models::{BackgroundIdea, GenerateBackgroundRequest, PromptBundle};
use crate::thumbnail::ai_provider::ActiveProviderConfig;

pub const ANTI_TEXT_NEGATIVE_PROMPT: &str =
    "text, subtitles, captions, watermark, logo, signature, letters, typography, words, blurry artifacts, distorted faces";

pub struct PromptEngine;

impl PromptEngine {
    /// Smart Background Matching heuristic (works 100% offline or as AI seed).
    pub fn smart_match_idea(quote: &str, theme: &str, mood: &str, style: &str) -> BackgroundIdea {
        let low = format!("{quote} {theme} {mood} {style}").to_ascii_lowercase();
        let has_any = |kws: &[&str]| kws.iter().any(|k| low.contains(k));

        if has_any(&["sedih", "sad", "hujan", "kecewa", "sepi", "luka", "air mata", "emotional"]) {
            BackgroundIdea {
                theme: "Emotional".into(),
                mood: "Melancholic & Reflective".into(),
                dominant_colors: vec!["#0f172a".into(), "#38bdf8".into()],
                environment: "Rainy city street at night with empty wet pavement".into(),
                main_subject: "Soft bokeh streetlights and falling rain".into(),
                camera_movement: "Slow cinematic pull-back".into(),
                lighting: "Cool blue ambient night glow".into(),
                cinematic_style: "Moody atmospheric realism".into(),
                footage_keywords: vec!["rain night street".into(), "raindrops window".into(), "lonely night road".into()],
            }
        } else if has_any(&["sukses", "kaya", "bisnis", "uang", "luxury", "business", "harta", "karir"]) {
            BackgroundIdea {
                theme: "Success".into(),
                mood: "Ambitious & Confident".into(),
                dominant_colors: vec!["#18181b".into(), "#f59e0b".into()],
                environment: "Modern metropolitan skyline and glass skyscrapers at twilight".into(),
                main_subject: "Glowing city towers and luxury penthouse horizon".into(),
                camera_movement: "Slow aerial tilt-up".into(),
                lighting: "Warm golden hour reflections".into(),
                cinematic_style: "Executive luxury cinema".into(),
                footage_keywords: vec!["city skyline sunset".into(), "luxury architecture".into(), "modern office night".into()],
            }
        } else if has_any(&["cinta", "sayang", "pasangan", "love", "romantic", "hati", "rindu"]) {
            BackgroundIdea {
                theme: "Love".into(),
                mood: "Warm & Romantic".into(),
                dominant_colors: vec!["#7c2d12".into(), "#fb7185".into()],
                environment: "Quiet golden hour ocean beach with gentle waves".into(),
                main_subject: "Distant silhouette walking along sunset shore".into(),
                camera_movement: "Gentle pan right".into(),
                lighting: "Soft warm sunset backlight".into(),
                cinematic_style: "Dreamy romantic film".into(),
                footage_keywords: vec!["sunset beach couple".into(), "ocean golden hour".into(), "warm sunset sky".into()],
            }
        } else if has_any(&["islam", "allah", "doa", "sabar", "syukur", "masjid", "iman", "spiritual", "tenang"]) {
            BackgroundIdea {
                theme: "Islamic".into(),
                mood: "Serene & Spiritual".into(),
                dominant_colors: vec!["#064e3b".into(), "#fbbf24".into()],
                environment: "Peaceful mosque courtyard and calm desert dawn".into(),
                main_subject: "Mosque silhouette against soft morning sky".into(),
                camera_movement: "Slow serene tilt-up".into(),
                lighting: "Warm dawn lantern & sunrise glow".into(),
                cinematic_style: "Calm spiritual cinema".into(),
                footage_keywords: vec!["mosque sunrise".into(), "islamic architecture".into(), "calm desert dawn".into()],
            }
        } else if has_any(&["filosofi", "hidup", "alam", "hutan", "laut", "gunung", "langit", "philosophical"]) {
            BackgroundIdea {
                theme: "Philosophy".into(),
                mood: "Contemplative & Deep".into(),
                dominant_colors: vec!["#0f2922".into(), "#94a3b8".into()],
                environment: "Misty pine forest and vast ocean cliffs".into(),
                main_subject: "Sunlight piercing through ancient forest mist".into(),
                camera_movement: "Slow Ken Burns drift".into(),
                lighting: "Volumetric morning god-rays".into(),
                cinematic_style: "Documentary nature cinema".into(),
                footage_keywords: vec!["misty forest".into(), "ocean waves aerial".into(), "mountain clouds".into()],
            }
        } else {
            BackgroundIdea {
                theme: if theme.eq_ignore_ascii_case("auto") { "Motivation".into() } else { theme.to_string() },
                mood: if mood.trim().is_empty() { "Inspirational".into() } else { mood.to_string() },
                dominant_colors: vec!["#115e59".into(), "#f59e0b".into()],
                environment: "High mountain ridge above drifting clouds at sunrise".into(),
                main_subject: "Lone person climbing toward golden sunrise peak".into(),
                camera_movement: "Slow cinematic push-in".into(),
                lighting: "Dramatic golden sunrise rim light".into(),
                cinematic_style: format!("Cinematic {style}"),
                footage_keywords: vec!["mountain sunrise".into(), "running sunrise".into(), "climbing peak".into()],
            }
        }
    }

    pub fn build_prompt_bundle(req: &GenerateBackgroundRequest, idea: &BackgroundIdea) -> PromptBundle {
        let custom = req.custom_prompt.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let ratio_desc = match req.aspect_ratio.as_str() {
            "16:9" => "widescreen 16:9",
            "1:1" => "square 1:1",
            "4:5" => "portrait 4:5",
            _ => "vertical 9:16",
        };
        let scene_desc = if let Some(cp) = custom {
            cp.to_string()
        } else {
            format!("{}, {}", idea.main_subject, idea.environment)
        };

        let main_prompt = format!(
            "Create a cinematic {ratio_desc} {} background video, {}, {}, {}, {}, shallow depth of field, professional film look, no text, no subtitles, no watermark, no logo, {}",
            req.style,
            scene_desc,
            idea.lighting,
            idea.camera_movement,
            idea.mood,
            ratio_desc
        );

        PromptBundle {
            main_prompt,
            negative_prompt: ANTI_TEXT_NEGATIVE_PROMPT.to_string(),
            camera_movement: idea.camera_movement.clone(),
            lighting_instruction: idea.lighting.clone(),
            scene_description: scene_desc,
            color_grading: format!("{} palette ({})", idea.cinematic_style, idea.dominant_colors.join(", ")),
            motion_description: format!("{} ({}s smooth motion)", idea.camera_movement, req.duration),
        }
    }

    /// Uses AryoClip's configured LLM if available; falls back seamlessly to `smart_match_idea`.
    pub async fn analyze_and_build(
        cfg: ActiveProviderConfig,
        req: &GenerateBackgroundRequest,
    ) -> (BackgroundIdea, PromptBundle) {
        let fallback_idea = Self::smart_match_idea(&req.quote_text, &req.theme, &req.mood, &req.style);
        if cfg.api_key.is_none() && !cfg.key_optional {
            let bundle = Self::build_prompt_bundle(req, &fallback_idea);
            return (fallback_idea, bundle);
        }

        let sys = "You are a Cinematic AI Background Director. Analyze the quote and return ONLY valid JSON: \
            {\"theme\":\"...\",\"mood\":\"...\",\"dominant_colors\":[\"#hex1\",\"#hex2\"],\
            \"environment\":\"...\",\"main_subject\":\"...\",\"camera_movement\":\"...\",\
            \"lighting\":\"...\",\"cinematic_style\":\"...\",\"footage_keywords\":[\"kw1\",\"kw2\",\"kw3\"]}. \
            All visual descriptions must be in English for stock/video generation and NEVER include text, subtitles, or logos.";
        let usr = format!(
            "Quote: {}\nTheme: {}\nMood: {}\nStyle: {}\nCustom Prompt: {}\nAspect: {}",
            req.quote_text,
            req.theme,
            req.mood,
            req.style,
            req.custom_prompt.as_deref().unwrap_or("-"),
            req.aspect_ratio
        );

        let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .ok();

        if let Some(c) = client {
            let mut body = json!({
                "model": cfg.model,
                "messages": [
                    {"role": "system", "content": sys},
                    {"role": "user", "content": usr}
                ],
                "temperature": 0.45,
                "response_format": {"type": "json_object"}
            });
            let mut req_b = c.post(&url).json(&body);
            if let Some(ref k) = cfg.api_key {
                req_b = req_b.bearer_auth(k);
            }
            if let Ok(resp) = req_b.send().await {
                if resp.status().is_success() {
                    if let Ok(env) = resp.json::<Value>().await {
                        let content = env["choices"][0]["message"]["content"].as_str().unwrap_or("");
                        if let Some(parsed) = extract_json(content) {
                            let idea = BackgroundIdea {
                                theme: parsed["theme"].as_str().unwrap_or(&fallback_idea.theme).to_string(),
                                mood: parsed["mood"].as_str().unwrap_or(&fallback_idea.mood).to_string(),
                                dominant_colors: parsed["dominant_colors"]
                                    .as_array()
                                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                                    .filter(|v: &Vec<String>| !v.is_empty())
                                    .unwrap_or_else(|| fallback_idea.dominant_colors.clone()),
                                environment: parsed["environment"].as_str().unwrap_or(&fallback_idea.environment).to_string(),
                                main_subject: parsed["main_subject"].as_str().unwrap_or(&fallback_idea.main_subject).to_string(),
                                camera_movement: parsed["camera_movement"].as_str().unwrap_or(&fallback_idea.camera_movement).to_string(),
                                lighting: parsed["lighting"].as_str().unwrap_or(&fallback_idea.lighting).to_string(),
                                cinematic_style: parsed["cinematic_style"].as_str().unwrap_or(&fallback_idea.cinematic_style).to_string(),
                                footage_keywords: parsed["footage_keywords"]
                                    .as_array()
                                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                                    .filter(|v: &Vec<String>| !v.is_empty())
                                    .unwrap_or_else(|| fallback_idea.footage_keywords.clone()),
                            };
                            let bundle = Self::build_prompt_bundle(req, &idea);
                            return (idea, bundle);
                        }
                    }
                }
            }
            let _ = body.take();
        }

        let bundle = Self::build_prompt_bundle(req, &fallback_idea);
        (fallback_idea, bundle)
    }
}

fn extract_json(raw: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        if v.is_object() {
            return Some(v);
        }
    }
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    if e > s {
        serde_json::from_str::<Value>(&raw[s..=e]).ok()
    } else {
        None
    }
}
