use uuid::Uuid;

use crate::background_generator::models::{
    BackgroundIdea, BackgroundScene, GenerateBackgroundRequest, PromptBundle,
};
use crate::background_generator::utc_now_iso;

pub struct SceneGenerator;

impl SceneGenerator {
    /// Splits a quote & idea into sequential cinematic scenes covering the requested duration.
    pub fn generate_scenes(
        bg_project_id: &str,
        req: &GenerateBackgroundRequest,
        idea: &BackgroundIdea,
        prompt: &PromptBundle,
    ) -> Vec<BackgroundScene> {
        let total_dur = req.duration.clamp(5, 180) as f64;
        let scene_count: usize = if total_dur <= 10.0 {
            1
        } else if total_dur <= 20.0 {
            2
        } else {
            3
        };

        let per_scene = (total_dur / scene_count as f64).max(3.0);
        let now = utc_now_iso();

        let movements = ["slow_zoom_in", "pan_right", "cinematic_push", "slow_zoom_out"];
        let descriptions = if scene_count == 1 {
            vec![prompt.scene_description.clone()]
        } else if scene_count == 2 {
            vec![
                format!("Opening atmosphere: {}", idea.environment),
                format!("Climax focal visual: {}, {}", idea.main_subject, idea.lighting),
            ]
        } else {
            vec![
                format!("Scene 1 (Setup): {}, moody establishing shot", idea.environment),
                format!("Scene 2 (Struggle/Focus): {}, dynamic detail shot", idea.main_subject),
                format!("Scene 3 (Resolution): {}, {}", idea.environment, idea.lighting),
            ]
        };

        descriptions
            .into_iter()
            .enumerate()
            .map(|(i, desc)| {
                let cam = movements[i % movements.len()].to_string();
                let img_p = format!(
                    "{}, {}, {}, cinematic film still, no text, no watermark, {}",
                    desc, idea.lighting, idea.cinematic_style, req.aspect_ratio
                );
                let vid_p = format!(
                    "{}, {}, {}, smooth {} camera motion, no text, no subtitles, no logo",
                    desc, idea.lighting, idea.mood, cam.replace('_', " ")
                );
                BackgroundScene {
                    id: format!("bgs_{}", Uuid::new_v4().simple()),
                    background_project_id: bg_project_id.to_string(),
                    scene_number: (i + 1) as i64,
                    scene_description: desc,
                    image_prompt: img_p,
                    video_prompt: vid_p,
                    camera_movement: cam,
                    duration: per_scene,
                    transition: if i == 0 { "cut".into() } else { "crossfade".into() },
                    asset_path: String::new(),
                    status: "pending".into(),
                    created_at: now.clone(),
                }
            })
            .collect()
    }
}
