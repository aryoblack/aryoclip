//! AI Storyboard Engine (`StoryboardService`) for AryoClip Quote Video Generator.
//!
//! Splits a quote into timed scenes based on target video duration (15s/30s/45s/60s/custom),
//! ensuring synchronized voice-over segments, subtitle timing, animations, text positions,
//! transitions, and music cues.

use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::quote::models::{QuoteItem, QuoteScene, QuoteStoryboard};
use crate::quote::{utc_now_iso, QuoteError, QuoteResult};

pub struct StoryboardService;

impl StoryboardService {
    /// Determines optimal scene count based on video duration.
    pub fn recommended_scene_count(duration_s: u32) -> usize {
        match duration_s {
            0..=18 => 3,
            19..=35 => 4,
            36..=50 => 5,
            _ => 6,
        }
    }

    /// Generates and persists a synchronized storyboard for a given project & quote item.
    pub fn generate_and_store(
        conn: &Connection,
        project_id: &str,
        item: &QuoteItem,
        duration_s: u32,
        visual_style: &str,
        animation_template: &str,
        transition: &str,
    ) -> QuoteResult<QuoteStoryboard> {
        let now = utc_now_iso();
        let total_dur = duration_s.max(5) as f64;
        let target_scenes = Self::recommended_scene_count(duration_s);

        // Build scene text segments from hook -> main_message sentences -> closing
        let mut raw_segments: Vec<(String, &str, &str)> = Vec::new();
        if !item.hook.trim().is_empty() {
            raw_segments.push((item.hook.trim().to_string(), "intro_soft", "top_center"));
        }

        // Split main_message into natural clauses if we need more scenes
        let main_parts = split_into_clauses(&item.main_message, target_scenes.saturating_sub(2).max(1));
        for (idx, part) in main_parts.into_iter().enumerate() {
            let cue = if idx == 0 { "build_up" } else { "emotional_peak" };
            raw_segments.push((part, cue, "center"));
        }

        if !item.closing.trim().is_empty() {
            raw_segments.push((item.closing.trim().to_string(), "outro_fade", "center"));
        }
        if raw_segments.is_empty() {
            raw_segments.push((item.quote_text.trim().to_string(), "steady", "center"));
        }

        // Compute proportional scene durations based on word counts so voice-over & visuals stay in sync
        let weights: Vec<f64> = raw_segments
            .iter()
            .map(|(txt, _, _)| (txt.split_whitespace().count().max(3)) as f64)
            .collect();
        let total_weight: f64 = weights.iter().sum::<f64>().max(1.0);

        // Soft-delete previous storyboards for this project & replace active scenes
        conn.execute(
            "UPDATE quote_storyboards SET deleted_at = ?1, updated_at = ?1 WHERE project_id = ?2 AND deleted_at IS NULL",
            params![now, project_id],
        )?;
        conn.execute("DELETE FROM quote_scenes WHERE project_id = ?1", params![project_id])?;

        let sb_id = format!("qsb_{}", Uuid::new_v4().simple());
        conn.execute(
            "INSERT INTO quote_storyboards
             (id, project_id, quote_item_id, total_duration_s, scene_count, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?6)",
            params![sb_id, project_id, item.id, total_dur, raw_segments.len() as i64, now],
        )?;

        let mut scenes = Vec::with_capacity(raw_segments.len());
        let mut cursor = 0.0f64;
        let last_idx = raw_segments.len().saturating_sub(1);

        for (i, ((text, music_cue, pos), w)) in raw_segments.into_iter().zip(weights.into_iter()).enumerate() {
            let seg_dur = if i == last_idx {
                (total_dur - cursor).max(1.5)
            } else {
                ((w / total_weight) * total_dur).max(2.0)
            };
            let start_s = (cursor * 100.0).round() / 100.0;
            let end_s = ((cursor + seg_dur).min(total_dur) * 100.0).round() / 100.0;
            let actual_dur = (end_s - start_s).max(1.0);
            cursor = end_s;

            let scene_id = format!("qsc_{}", Uuid::new_v4().simple());
            let bg_prompt = format!("{visual_style} — scene {} atmosphere for: {}", i + 1, item.emotional_category);
            let scene_anim = if i == 0 && animation_template == "fade_out" {
                "fade_in".to_string()
            } else {
                animation_template.to_string()
            };

            conn.execute(
                "INSERT INTO quote_scenes
                 (id, project_id, scene_number, duration_s, hook, quote_text, narration, subtitle,
                  suggested_visual, text_animation, transition, storyboard_id, start_s, end_s,
                  background_visual, text_position, music_cue, voice_segment, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?19)",
                params![
                    scene_id,
                    project_id,
                    (i + 1) as i64,
                    actual_dur,
                    if i == 0 { &text } else { "" },
                    text,
                    text,
                    text,
                    bg_prompt,
                    scene_anim,
                    transition,
                    sb_id,
                    start_s,
                    end_s,
                    bg_prompt,
                    pos,
                    music_cue,
                    text,
                    now,
                ],
            )?;

            scenes.push(QuoteScene {
                id: scene_id,
                project_id: project_id.to_string(),
                storyboard_id: Some(sb_id.clone()),
                scene_number: (i + 1) as u32,
                start_s,
                end_s,
                duration_s: actual_dur,
                quote_text: text.clone(),
                background_visual: bg_prompt,
                animation: scene_anim,
                text_position: pos.to_string(),
                transition: transition.to_string(),
                music_cue: music_cue.to_string(),
                voice_segment: text,
                created_at: now.clone(),
                updated_at: now.clone(),
            });
        }

        Ok(QuoteStoryboard {
            id: sb_id,
            project_id: project_id.to_string(),
            quote_item_id: Some(item.id.clone()),
            total_duration_s: total_dur,
            scene_count: scenes.len(),
            scenes,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn load_latest(conn: &Connection, project_id: &str) -> QuoteResult<Option<QuoteStoryboard>> {
        let sb_row = conn
            .query_row(
                "SELECT id, project_id, quote_item_id, total_duration_s, scene_count, created_at, updated_at
                 FROM quote_storyboards
                 WHERE project_id = ?1 AND deleted_at IS NULL
                 ORDER BY updated_at DESC LIMIT 1",
                params![project_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, f64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .ok();

        let Some((id, pid, qid, total_dur, _cnt, created_at, updated_at)) = sb_row else {
            return Ok(None);
        };

        let mut stmt = conn.prepare(
            "SELECT id, project_id, storyboard_id, scene_number, start_s, end_s, duration_s,
                    quote_text, background_visual, text_animation, text_position, transition,
                    music_cue, voice_segment, created_at, updated_at
             FROM quote_scenes
             WHERE storyboard_id = ?1 OR (storyboard_id IS NULL AND project_id = ?2)
             ORDER BY scene_number ASC",
        )?;
        let rows = stmt.query_map(params![id, pid], |r| {
            Ok(QuoteScene {
                id: r.get(0)?,
                project_id: r.get(1)?,
                storyboard_id: r.get(2)?,
                scene_number: r.get::<_, i64>(3)? as u32,
                start_s: r.get(4)?,
                end_s: r.get(5)?,
                duration_s: r.get(6)?,
                quote_text: r.get(7)?,
                background_visual: r.get(8)?,
                animation: r.get(9)?,
                text_position: r.get(10)?,
                transition: r.get(11)?,
                music_cue: r.get(12)?,
                voice_segment: r.get(13)?,
                created_at: r.get(14)?,
                updated_at: r.get(15)?,
            })
        })?;

        let mut scenes = Vec::new();
        for row in rows {
            scenes.push(row?);
        }

        Ok(Some(QuoteStoryboard {
            id,
            project_id: pid,
            quote_item_id: qid,
            total_duration_s: total_dur,
            scene_count: scenes.len(),
            scenes,
            created_at,
            updated_at,
        }))
    }

    pub fn update_scene(conn: &Connection, scene: &QuoteScene) -> QuoteResult<QuoteScene> {
        let now = utc_now_iso();
        let dur = (scene.end_s - scene.start_s).max(0.5);
        let changed = conn.execute(
            "UPDATE quote_scenes
             SET quote_text=?1, narration=?2, subtitle=?1, background_visual=?3,
                 suggested_visual=?3, text_animation=?4, text_position=?5, transition=?6,
                 music_cue=?7, voice_segment=?2, start_s=?8, end_s=?9, duration_s=?10, updated_at=?11
             WHERE id=?12",
            params![
                scene.quote_text.trim(),
                scene.voice_segment.trim(),
                scene.background_visual.trim(),
                scene.animation,
                scene.text_position,
                scene.transition,
                scene.music_cue,
                scene.start_s,
                scene.end_s,
                dur,
                now,
                scene.id,
            ],
        )?;
        if changed == 0 {
            return Err(QuoteError::NotFound(format!("Scene '{}' tidak ditemukan", scene.id)));
        }
        let mut out = scene.clone();
        out.duration_s = dur;
        out.updated_at = now;
        Ok(out)
    }

    /// Re-synchronizes scene timestamps to match actual synthesized voice-over duration.
    pub fn sync_scenes_to_audio_duration(scenes: &mut [QuoteScene], audio_duration_s: f64) {
        if scenes.is_empty() || audio_duration_s <= 0.5 {
            return;
        }
        let total_orig: f64 = scenes.iter().map(|s| s.duration_s.max(0.5)).sum();
        if total_orig <= 0.0 {
            return;
        }
        let scale = audio_duration_s / total_orig;
        let mut cursor = 0.0_f64;
        let last = scenes.len() - 1;
        for (i, sc) in scenes.iter_mut().enumerate() {
            sc.start_s = (cursor * 100.0).round() / 100.0;
            if i == last {
                sc.end_s = (audio_duration_s * 100.0).round() / 100.0;
            } else {
                sc.end_s = ((cursor + sc.duration_s * scale) * 100.0).round() / 100.0;
            }
            sc.duration_s = (sc.end_s - sc.start_s).max(0.5);
            cursor = sc.end_s;
        }
    }
}

fn split_into_clauses(text: &str, target_parts: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if target_parts <= 1 {
        return vec![trimmed.to_string()];
    }
    // Split on sentence or comma boundaries first
    let mut parts: Vec<String> = trimmed
        .split(['.', ';', '!', '?'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    if parts.len() < target_parts && parts.len() == 1 {
        let comma_parts: Vec<String> = trimmed
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if comma_parts.len() > 1 {
            parts = comma_parts;
        }
    }

    if parts.len() < target_parts && parts.len() == 1 {
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if words.len() >= 8 {
            let chunk = (words.len() + target_parts - 1) / target_parts;
            parts = words
                .chunks(chunk.max(3))
                .map(|c| c.join(" "))
                .collect();
        }
    }

    if parts.is_empty() {
        vec![trimmed.to_string()]
    } else {
        parts
    }
}
