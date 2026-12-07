//! Quote Video Generator Orchestrator & Async Batch Job Manager (`QuoteGeneratorService` / `QuoteJobManager`).
//!
//! Coordinates:
//! - Project creation, editing, soft-deletion, and bundle retrieval.
//! - AI quote generation + storyboard creation + visual/voice/music/subtitle preparation.
//! - Bounded-concurrency async batch rendering (`tokio::sync::Semaphore`, max 2 concurrent renders).
//! - Real-time job progress tracking, per-job cancellation, retry reusing intermediate assets,
//!   isolated error handling (failure of 1 job never stops a batch), and render audit logging.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::quote::ai_service::{AryoClipLlmProvider, QuoteAIService, QuoteLlmProvider};
use crate::quote::migrations::{open_db, run_migrations};
use crate::quote::models::{
    BatchGenerationResult, JobStatus, QuoteAnimation, QuoteAsset, QuoteDashboardSummary,
    QuoteGenerationHistoryEntry, QuoteGenerationInput, QuoteItem, QuoteProject, QuoteProjectBundle,
    QuoteRenderJob, QuoteRenderLog, QuoteScene, QuoteStoryboard, QuoteTemplate, QuoteVoiceProfile,
    SubtitleMode, VideoRatio,
};
use crate::quote::music_service::MusicService;
use crate::quote::render_service::{QuoteRenderService, RenderSpec};
use crate::quote::storyboard_service::StoryboardService;
use crate::quote::subtitle_service::{SubtitleService, SubtitleStyleConfig};
use crate::quote::template_service::QuoteTemplateService;
use crate::quote::visual_service::VisualAssetService;
use crate::quote::voice_service::VoiceOverService;
use crate::quote::{
    resolve_db_path, sanitize_filename, utc_now_iso, validate_duration, QuoteError, QuoteResult,
};

/// Maximum concurrent FFmpeg render processes to protect CPU/RAM stability.
const MAX_CONCURRENT_RENDERS: usize = 2;

/// Coordinates async job execution, cancellation flags, and bounded render concurrency.
pub struct QuoteJobManager {
    semaphore: Arc<Semaphore>,
    cancel_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl QuoteJobManager {
    pub fn new() -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_RENDERS)),
            cancel_flags: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register_cancel_flag(&self, job_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.cancel_flags.lock() {
            map.insert(job_id.to_string(), Arc::clone(&flag));
        }
        flag
    }

    pub fn signal_cancel(&self, job_id: &str) -> bool {
        if let Ok(map) = self.cancel_flags.lock() {
            if let Some(flag) = map.get(job_id) {
                flag.store(true, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    pub fn remove_cancel_flag(&self, job_id: &str) {
        if let Ok(mut map) = self.cancel_flags.lock() {
            map.remove(job_id);
        }
    }

    pub fn semaphore(&self) -> Arc<Semaphore> {
        Arc::clone(&self.semaphore)
    }
}

impl Default for QuoteJobManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Top-level facade exposed to Tauri commands and integration tests.
pub struct QuoteGeneratorService {
    pub data_dir: PathBuf,
    pub engine_dir: PathBuf,
    pub output_dir: PathBuf,
    pub db_path: PathBuf,
    pub jobs: Arc<QuoteJobManager>,
}

impl QuoteGeneratorService {
    pub fn new(data_dir: PathBuf, engine_dir: PathBuf, output_dir: PathBuf) -> QuoteResult<Self> {
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&output_dir)?;
        let db_path = resolve_db_path(&data_dir);
        let mut conn = open_db(&db_path)?;
        run_migrations(&mut conn)?;

        // Mark any previously interrupted active jobs as failed on clean startup
        let now = utc_now_iso();
        let _ = conn.execute(
            "UPDATE quote_render_jobs
             SET status='failed', error_message='Aplikasi ditutup saat proses berjalan', updated_at=?1
             WHERE status IN ('generating_quote','generating_voice','preparing_visual','rendering')",
            params![now],
        );

        Ok(Self {
            data_dir,
            engine_dir,
            output_dir,
            db_path,
            jobs: Arc::new(QuoteJobManager::new()),
        })
    }

    pub fn conn(&self) -> QuoteResult<Connection> {
        open_db(&self.db_path)
    }

    pub fn dashboard_summary(&self) -> QuoteResult<QuoteDashboardSummary> {
        let conn = self.conn()?;
        let total_projects: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_projects WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let total_rendered_videos: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_render_jobs WHERE status = 'completed'",
            [],
            |r| r.get(0),
        )?;
        let active_jobs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_render_jobs WHERE status IN ('pending','generating_quote','generating_voice','preparing_visual','rendering')",
            [],
            |r| r.get(0),
        )?;
        let failed_jobs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_render_jobs WHERE status = 'failed'",
            [],
            |r| r.get(0),
        )?;
        let total_templates: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_templates WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let total_assets: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_assets WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let recent_jobs = self.list_jobs(10)?;
        let recent_projects = self.list_projects(10)?;

        Ok(QuoteDashboardSummary {
            total_projects,
            total_rendered_videos,
            active_jobs,
            failed_jobs,
            total_templates,
            total_assets,
            recent_jobs,
            recent_projects,
        })
    }

    /// Creates a new quote project record compatible with both legacy and v2 columns.
    pub fn create_project(&self, input: &QuoteGenerationInput) -> QuoteResult<QuoteProject> {
        validate_duration(input.duration_s)?;
        let conn = self.conn()?;
        let now = utc_now_iso();
        let id = format!("qp_{}", Uuid::new_v4().simple());

        let effective_niche = input
            .custom_niche
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.niche)
            .trim()
            .to_string();
        let effective_theme = input
            .custom_theme
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&input.theme)
            .trim()
            .to_string();
        let title = input
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| format!("{effective_niche} — {effective_theme}"));

        let ratio = VideoRatio::from_str_loose(&input.video_ratio);
        // Normalize legacy `duration_s` column to 15/30/45/60 while preserving exact custom duration in `duration_custom_s`
        let legacy_dur: u32 = match input.duration_s {
            0..=22 => 15,
            23..=37 => 30,
            38..=52 => 45,
            _ => 60,
        };
        let meta = serde_json::to_value(input)?;
        let voice_cfg = json!({
            "preset": input.voice_preset,
            "speed": input.voice_speed.unwrap_or(1.0),
            "pitch": input.voice_pitch.unwrap_or(0),
            "profile_id": input.voice_profile_id,
        });
        let sub_cfg = json!({
            "style": input.subtitle_style,
            "font": input.subtitle_font.as_deref().unwrap_or("Poppins-ExtraBold"),
            "font_size": input.subtitle_font_size.unwrap_or(58),
            "position": input.subtitle_position.as_deref().unwrap_or("center"),
            "keywords": input.subtitle_keywords.clone().unwrap_or_default(),
            "animation": input.animation_template.as_deref().unwrap_or("cinematic_reveal"),
        });
        let vis_cfg = json!({
            "style": input.visual_style,
            "source": input.visual_source.as_deref().unwrap_or("local"),
            "asset_id": input.visual_asset_id,
            "blur": input.background_blur.unwrap_or(2),
            "overlay_darkness": input.overlay_darkness.unwrap_or(0.45),
        });

        conn.execute(
            "INSERT INTO quote_projects
             (id, title, topic, language, tone, duration_s, resolution, template_id, quote_template_id,
              voice_config, subtitle_config, visual_config, status,
              niche, theme, video_ratio, visual_style, voice_preset, subtitle_style,
              music_style, duration_custom_s, metadata_json, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,?8,?9,?10,?11,'draft',?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?21)",
            params![
                id,
                title,
                input.topic_hint.as_deref().unwrap_or(""),
                input.language,
                effective_theme,
                legacy_dur as i64,
                ratio.resolution_str(),
                input.template_id,
                voice_cfg.to_string(),
                sub_cfg.to_string(),
                vis_cfg.to_string(),
                effective_niche,
                effective_theme,
                ratio.as_str(),
                input.visual_style,
                input.voice_preset,
                input.subtitle_style,
                input.music_style,
                input.duration_s as i64,
                meta.to_string(),
                now,
            ],
        )?;

        self.get_project(&id)
    }

    pub fn get_project(&self, project_id: &str) -> QuoteResult<QuoteProject> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, title, niche, theme, language, duration_custom_s, video_ratio, visual_style,
                    voice_preset, subtitle_style, music_style, COALESCE(quote_template_id, template_id),
                    status, metadata_json, created_at, updated_at
             FROM quote_projects WHERE id = ?1 AND deleted_at IS NULL",
            params![project_id],
            map_project_row,
        )
        .map_err(|_| QuoteError::NotFound(format!("Project '{project_id}' tidak ditemukan")))
    }

    pub fn list_projects(&self, limit: usize) -> QuoteResult<Vec<QuoteProject>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, title, niche, theme, language, duration_custom_s, video_ratio, visual_style,
                    voice_preset, subtitle_style, music_style, COALESCE(quote_template_id, template_id),
                    status, metadata_json, created_at, updated_at
             FROM quote_projects WHERE deleted_at IS NULL
             ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.clamp(1, 200) as i64], map_project_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_project(&self, project_id: &str) -> QuoteResult<()> {
        let conn = self.conn()?;
        let now = utc_now_iso();
        let changed = conn.execute(
            "UPDATE quote_projects SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, project_id],
        )?;
        if changed == 0 {
            return Err(QuoteError::NotFound(format!("Project '{project_id}' tidak ditemukan")));
        }
        Ok(())
    }

    pub fn get_project_bundle(&self, project_id: &str) -> QuoteResult<QuoteProjectBundle> {
        let conn = self.conn()?;
        let project = self.get_project(project_id)?;
        let items = QuoteAIService::list_items(&conn, project_id)?;
        let storyboard = StoryboardService::load_latest(&conn, project_id)?;
        let jobs = self.list_jobs_for_project(project_id)?;
        Ok(QuoteProjectBundle {
            project,
            items,
            storyboard,
            jobs,
        })
    }

    /// Generates `count` original AI quotes for a project and auto-builds an initial storyboard.
    pub async fn generate_quotes_for_project(
        &self,
        project_id: &str,
        count: usize,
        provider_override: Option<&dyn QuoteLlmProvider>,
    ) -> QuoteResult<QuoteProjectBundle> {
        let project = self.get_project(project_id)?;
        let input: QuoteGenerationInput =
            serde_json::from_value(project.metadata_json.clone()).unwrap_or_default();
        let default_provider = {
            let conn = self.conn()?;
            AryoClipLlmProvider::from_db(&conn)
        };
        let active_provider: Option<&dyn QuoteLlmProvider> = match provider_override {
            Some(p) => Some(p),
            None if default_provider.is_configured() => Some(&default_provider),
            None => None,
        };

        let items = QuoteAIService::generate_and_store(&self.db_path, project_id, &input, count, active_provider).await?;
        if let Some(first) = items.first() {
            let conn = self.conn()?;
            let anim = input
                .animation_template
                .as_deref()
                .unwrap_or("cinematic_reveal");
            let _ = StoryboardService::generate_and_store(
                &conn,
                project_id,
                first,
                project.duration_s,
                &project.visual_style,
                anim,
                "crossfade",
            )?;
        }
        self.get_project_bundle(project_id)
    }

    pub fn regenerate_storyboard(&self, project_id: &str) -> QuoteResult<QuoteStoryboard> {
        let conn = self.conn()?;
        let project = self.get_project(project_id)?;
        let items = QuoteAIService::list_items(&conn, project_id)?;
        let selected = items
            .iter()
            .find(|i| i.is_selected)
            .or_else(|| items.first())
            .cloned()
            .ok_or_else(|| QuoteError::Validation("Generate atau pilih quote terlebih dahulu".into()))?;
        let input: QuoteGenerationInput =
            serde_json::from_value(project.metadata_json.clone()).unwrap_or_default();
        let anim = input
            .animation_template
            .as_deref()
            .unwrap_or("cinematic_reveal");
        StoryboardService::generate_and_store(
            &conn,
            project_id,
            &selected,
            project.duration_s,
            &project.visual_style,
            anim,
            "crossfade",
        )
    }

    pub async fn ensure_and_regenerate_storyboard(&self, project_id: &str) -> QuoteResult<QuoteStoryboard> {
        let has_items = {
            let conn = self.conn()?;
            !QuoteAIService::list_items(&conn, project_id)?.is_empty()
        };
        if !has_items {
            let bundle = self.generate_quotes_for_project(project_id, 1, None).await?;
            if let Some(sb) = bundle.storyboard {
                return Ok(sb);
            }
        }
        self.regenerate_storyboard(project_id)
    }

    pub fn update_quote_item(&self, item: &QuoteItem) -> QuoteResult<QuoteItem> {
        let conn = self.conn()?;
        QuoteAIService::update_quote_item(&conn, item)
    }

    pub fn select_quote_item(&self, project_id: &str, item_id: &str) -> QuoteResult<QuoteProjectBundle> {
        let conn = self.conn()?;
        QuoteAIService::select_quote_item(&conn, project_id, item_id)?;
        let _ = self.regenerate_storyboard(project_id);
        self.get_project_bundle(project_id)
    }

    pub fn update_scene(&self, scene: &QuoteScene) -> QuoteResult<QuoteScene> {
        let conn = self.conn()?;
        StoryboardService::update_scene(&conn, scene)
    }

    /// Enqueues a single project render job asynchronously and returns the job record immediately.
    pub fn enqueue_render_job(
        self: &Arc<Self>,
        project_id: &str,
        batch_id: Option<String>,
    ) -> QuoteResult<QuoteRenderJob> {
        let conn = self.conn()?;
        let _ = self.get_project(project_id)?;
        let items = QuoteAIService::list_items(&conn, project_id)?;
        let quote_item_id = items.into_iter().find(|i| i.is_selected).map(|i| i.id);

        let now = utc_now_iso();
        let job_id = format!("qrj_{}", Uuid::new_v4().simple());
        conn.execute(
            "INSERT INTO quote_render_jobs
             (id, batch_id, project_id, quote_item_id, status, progress, current_step,
              created_at, updated_at)
             VALUES (?1,?2,?3,?4,'pending',0.0,'Menunggu antrean',?5,?5)",
            params![job_id, batch_id, project_id, quote_item_id, now],
        )?;
        self.log_job(&job_id, "info", "queue", "Job ditambahkan ke antrean render");

        let job = self.get_job(&job_id)?;
        Self::spawn_background_job(Arc::clone(self), job_id);

        Ok(job)
    }

    /// Launches a batch of `quantity` distinct quote videos in parallel-safe bounded queue.
    pub fn start_batch_generation(
        self: &Arc<Self>,
        input: QuoteGenerationInput,
    ) -> QuoteResult<BatchGenerationResult> {
        validate_duration(input.duration_s)?;
        let qty = input.quantity.unwrap_or(1).clamp(1, 25) as usize;
        let batch_id = format!("qbatch_{}", Uuid::new_v4().simple());

        let mut project_ids = Vec::with_capacity(qty);
        let mut job_ids = Vec::with_capacity(qty);

        for i in 0..qty {
            let mut single = input.clone();
            single.quantity = Some(1);
            let base_title = input
                .title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&input.niche);
            single.title = Some(if qty > 1 {
                format!("{base_title} #{:02}", i + 1)
            } else {
                base_title.to_string()
            });

            let proj = self.create_project(&single)?;
            let job = self.enqueue_render_job(&proj.id, Some(batch_id.clone()))?;
            project_ids.push(proj.id);
            job_ids.push(job.id);
        }

        Ok(BatchGenerationResult {
            batch_id,
            project_ids,
            job_ids,
            count: qty,
        })
    }

    /// Executes a render job end-to-end (reusing valid intermediate assets on retry).
    pub async fn execute_job(
        &self,
        job_id: &str,
        provider_override: Option<&dyn QuoteLlmProvider>,
    ) -> QuoteResult<QuoteRenderJob> {
        let cancel_flag = self.jobs.register_cancel_flag(job_id);
        let sem = self.jobs.semaphore();
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| QuoteError::Render("Render semaphore closed".into()))?;

        let result = self
            .run_job_pipeline(job_id, Arc::clone(&cancel_flag), provider_override)
            .await;

        self.jobs.remove_cancel_flag(job_id);

        match result {
            Ok(job) => Ok(job),
            Err(QuoteError::Cancelled) => {
                self.update_job_state(job_id, JobStatus::Cancelled, 0.0, "Dibatalkan oleh pengguna", None);
                self.log_job(job_id, "warn", "cancel", "Job dibatalkan oleh pengguna");
                self.get_job(job_id)
            }
            Err(e) => {
                let msg = e.to_string();
                self.update_job_state(job_id, JobStatus::Failed, 0.0, "Gagal", Some(&msg));
                self.log_job(job_id, "error", "pipeline", &msg);
                if let Ok(job) = self.get_job(job_id) {
                    let _ = self.set_project_status(&job.project_id, "failed");
                }
                Err(e)
            }
        }
    }

    async fn run_job_pipeline(
        &self,
        job_id: &str,
        cancel_flag: Arc<AtomicBool>,
        provider_override: Option<&dyn QuoteLlmProvider>,
    ) -> QuoteResult<QuoteRenderJob> {
        let check_cancel = || -> QuoteResult<()> {
            if cancel_flag.load(Ordering::Relaxed) {
                Err(QuoteError::Cancelled)
            } else {
                Ok(())
            }
        };

        let mut job = self.get_job(job_id)?;
        let project = self.get_project(&job.project_id)?;
        let input: QuoteGenerationInput =
            serde_json::from_value(project.metadata_json.clone()).unwrap_or_default();
        let ratio = VideoRatio::from_str_loose(&project.video_ratio);
        let work_dir = self.data_dir.join("quote_work").join(&job.id);
        fs::create_dir_all(&work_dir)?;

        let started = utc_now_iso();
        {
            let conn = self.conn()?;
            conn.execute(
                "UPDATE quote_render_jobs SET started_at=?1, error_message=NULL, updated_at=?1 WHERE id=?2",
                params![started, job_id],
            )?;
        }
        self.set_project_status(&project.id, "rendering")?;

        // STEP 1: Generating Quote & Storyboard
        check_cancel()?;
        self.update_job_state(job_id, JobStatus::GeneratingQuote, 10.0, "Membuat quote & storyboard AI", None);
        self.log_job(job_id, "info", "quote", "Memeriksa/membuat quote & storyboard");

        let mut bundle = self.get_project_bundle(&project.id)?;
        if bundle.items.is_empty() {
            bundle = self
                .generate_quotes_for_project(&project.id, 1, provider_override)
                .await?;
        }
        let selected_quote = bundle
            .items
            .iter()
            .find(|i| i.is_selected)
            .or_else(|| bundle.items.first())
            .cloned()
            .ok_or_else(|| QuoteError::Validation("Quote tidak tersedia".into()))?;

        let mut storyboard = match bundle.storyboard {
            Some(sb) if !sb.scenes.is_empty() => sb,
            _ => self.regenerate_storyboard(&project.id)?,
        };

        // STEP 2: Generating Voice-Over (reuse intermediate voice file if retry & still exists)
        check_cancel()?;
        self.update_job_state(job_id, JobStatus::GeneratingVoice, 28.0, "Menghasilkan voice-over", None);
        let narration_text = storyboard
            .scenes
            .iter()
            .map(|s| s.voice_segment.as_str())
            .collect::<Vec<_>>()
            .join(". ");

        let voice_path: Option<PathBuf> = if !job.voice_path.is_empty() && Path::new(&job.voice_path).is_file() {
            self.log_job(job_id, "info", "voice", "Menggunakan ulang file voice-over intermediate");
            Some(PathBuf::from(&job.voice_path))
        } else {
            let synth = VoiceOverService::synthesize(
                &self.engine_dir,
                &work_dir,
                &narration_text,
                &project.voice_preset,
                input.voice_speed.unwrap_or(1.0),
                input.voice_pitch.unwrap_or(0),
            )
            .await?;
            if let Some(sv) = synth {
                self.log_job(
                    job_id,
                    "info",
                    "voice",
                    &format!("Voice-over selesai ({}, {:.1}s)", sv.engine, sv.duration_s),
                );
                // Sync scene timings if voice-over is longer than planned duration
                if sv.duration_s > project.duration_s as f64 {
                    StoryboardService::sync_scenes_to_audio_duration(&mut storyboard.scenes, sv.duration_s);
                }
                let p_str = sv.file_path.to_string_lossy().to_string();
                self.set_job_intermediate(job_id, "voice_path", &p_str);
                job.voice_path = p_str;
                Some(sv.file_path)
            } else {
                self.log_job(job_id, "info", "voice", "Mode tanpa voice-over");
                None
            }
        };

        // STEP 3: Preparing Visual, Music & Subtitle ASS
        check_cancel()?;
        self.update_job_state(job_id, JobStatus::PreparingVisual, 45.0, "Menyiapkan visual, musik & subtitle", None);

        let visual_path: PathBuf;
        let is_video_bg: bool;
        if !job.visual_path.is_empty() && Path::new(&job.visual_path).is_file() {
            visual_path = PathBuf::from(&job.visual_path);
            let ext = visual_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            is_video_bg = matches!(ext.as_str(), "mp4" | "mov" | "webm" | "mkv");
            self.log_job(job_id, "info", "visual", "Menggunakan ulang asset visual intermediate");
        } else {
            let asset = VisualAssetService::resolve_background_visual(
                &self.db_path,
                &self.data_dir,
                &self.engine_dir,
                &project.id,
                input.visual_source.as_deref().unwrap_or("ai_generated"),
                input.visual_asset_id.as_deref(),
                &project.niche,
                &project.visual_style,
                ratio,
                &selected_quote.suggested_visual,
            )
            .await?;
            is_video_bg = asset.asset_type == "video";
            visual_path = PathBuf::from(&asset.file_path);
            self.set_job_intermediate(job_id, "visual_path", &asset.file_path);
            self.log_job(
                job_id,
                "info",
                "visual",
                &format!("Visual siap: {} ({}, {})", asset.name, asset.source_type, asset.license_info),
            );
        }

        let target_dur = storyboard
            .scenes
            .last()
            .map(|s| s.end_s)
            .unwrap_or(project.duration_s as f64)
            .max(project.duration_s as f64);

        let music_path = if !job.music_path.is_empty() && Path::new(&job.music_path).is_file() {
            Some(PathBuf::from(&job.music_path))
        } else {
            let conn = self.conn()?;
            let resolved = MusicService::resolve_music_track(
                &conn,
                &self.engine_dir,
                &work_dir,
                &project.music_style,
                input.music_asset_id.as_deref(),
                target_dur,
            )?;
            if let Some(ref mp) = resolved {
                let s = mp.to_string_lossy().to_string();
                self.set_job_intermediate(job_id, "music_path", &s);
            }
            resolved
        };

        // Resolve template palette if a template is attached
        let (primary_hex, accent_hex) = if let Some(ref tid) = project.template_id {
            let conn = self.conn()?;
            if let Ok(tpl) = QuoteTemplateService::get(&conn, tid) {
                (
                    tpl.color_palette["primary"].as_str().unwrap_or("#FFFFFF").to_string(),
                    tpl.color_palette["accent"].as_str().unwrap_or("#F59E0B").to_string(),
                )
            } else {
                ("#FFFFFF".into(), "#F59E0B".into())
            }
        } else {
            ("#FFFFFF".into(), "#F59E0B".into())
        };

        let sub_style = SubtitleStyleConfig {
            mode: SubtitleMode::from_str_loose(&project.subtitle_style),
            font_name: input
                .subtitle_font
                .clone()
                .unwrap_or_else(|| "Poppins-ExtraBold".into()),
            font_size: input.subtitle_font_size.unwrap_or(58),
            primary_hex,
            accent_hex,
            outline_px: 3.0,
            shadow_px: 2.5,
            background_box: false,
            position: input
                .subtitle_position
                .clone()
                .unwrap_or_else(|| "center".into()),
            keywords: input.subtitle_keywords.clone().unwrap_or_default(),
            animation: QuoteAnimation::from_str_loose(
                input.animation_template.as_deref().unwrap_or("cinematic_reveal"),
            ),
        };
        let ass_path = work_dir.join("subtitles.ass");
        SubtitleService::generate_ass_file(&storyboard.scenes, ratio, &sub_style, &ass_path)?;
        self.set_job_intermediate(job_id, "subtitle_path", &ass_path.to_string_lossy());

        // STEP 4: FFmpeg Video Rendering
        check_cancel()?;
        self.update_job_state(job_id, JobStatus::Rendering, 55.0, "Merender video MP4 (FFmpeg)", None);
        self.log_job(job_id, "info", "render", "Memulai komposisi & encoding FFmpeg H.264/AAC");

        let out_folder = self.output_dir.join("QuoteVideos");
        fs::create_dir_all(&out_folder)?;
        let out_file = out_folder.join(format!(
            "{}_{}.mp4",
            sanitize_filename(&project.title),
            &job.id[job.id.len().saturating_sub(6)..]
        ));

        let render_spec = RenderSpec {
            background_path: visual_path,
            is_video_background: is_video_bg,
            subtitle_ass_path: ass_path,
            voice_path,
            music_path,
            output_path: out_file.clone(),
            ratio,
            duration_s: target_dur,
            fps: input.fps.unwrap_or(30),
            blur: input.background_blur.unwrap_or(2),
            overlay_darkness: input.overlay_darkness.unwrap_or(0.45),
            music_volume: input.music_volume.unwrap_or(0.18),
            music_ducking: input.music_ducking.unwrap_or(true),
        };

        let db_path_cb = self.db_path.clone();
        let jid_cb = job_id.to_string();
        let rendered = QuoteRenderService::render_mp4(
            &self.engine_dir,
            &render_spec,
            Arc::clone(&cancel_flag),
            move |pct| {
                // Map FFmpeg 0..100% into overall job 55..98%
                let overall = 55.0 + (pct * 0.43);
                if let Ok(c) = open_db(&db_path_cb) {
                    let _ = c.execute(
                        "UPDATE quote_render_jobs SET progress=?1, updated_at=?2 WHERE id=?3",
                        params![overall, utc_now_iso(), jid_cb],
                    );
                }
            },
        )
        .await?;

        let done_at = utc_now_iso();
        let out_str = rendered.to_string_lossy().to_string();
        {
            let conn = self.conn()?;
            conn.execute(
                "UPDATE quote_render_jobs
                 SET status='completed', progress=100.0, current_step='Selesai',
                     output_path=?1, completed_at=?2, updated_at=?2
                 WHERE id=?3",
                params![out_str, done_at, job_id],
            )?;
            conn.execute(
                "UPDATE quote_generation_history SET output_path=?1, status='completed' WHERE project_id=?2",
                params![out_str, project.id],
            )?;
        }
        self.set_project_status(&project.id, "completed")?;
        self.log_job(job_id, "info", "complete", &format!("Render selesai: {out_str}"));

        self.get_job(job_id)
    }

    pub fn cancel_job(&self, job_id: &str) -> QuoteResult<QuoteRenderJob> {
        let signalled = self.jobs.signal_cancel(job_id);
        if !signalled {
            let conn = self.conn()?;
            let now = utc_now_iso();
            conn.execute(
                "UPDATE quote_render_jobs SET status='cancelled', current_step='Dibatalkan', updated_at=?1
                 WHERE id=?2 AND status IN ('pending','generating_quote','generating_voice','preparing_visual','rendering')",
                params![now, job_id],
            )?;
        }
        self.log_job(job_id, "warn", "cancel", "Permintaan pembatalan diterima");
        self.get_job(job_id)
    }

    pub fn retry_job(self: &Arc<Self>, job_id: &str) -> QuoteResult<QuoteRenderJob> {
        let job = self.get_job(job_id)?;
        if job.status != "failed" && job.status != "cancelled" {
            return Err(QuoteError::Validation(
                "Hanya job dengan status failed atau cancelled yang dapat diulang".into(),
            ));
        }
        let now = utc_now_iso();
        {
            let conn = self.conn()?;
            conn.execute(
                "UPDATE quote_render_jobs
                 SET status='pending', progress=0.0, current_step='Menunggu retry',
                     error_message=NULL, retry_count=retry_count+1, updated_at=?1
                 WHERE id=?2",
                params![now, job_id],
            )?;
        }
        self.log_job(job_id, "info", "retry", "Mengulang job dengan memanfaatkan intermediate assets");

        Self::spawn_background_job(Arc::clone(self), job_id.to_string());

        self.get_job(job_id)
    }

    pub fn get_job(&self, job_id: &str) -> QuoteResult<QuoteRenderJob> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, batch_id, project_id, quote_item_id, status, progress, current_step,
                    output_path, voice_path, subtitle_path, visual_path, music_path,
                    error_message, retry_count, started_at, completed_at, created_at, updated_at
             FROM quote_render_jobs WHERE id = ?1",
            params![job_id],
            map_job_row,
        )
        .map_err(|_| QuoteError::NotFound(format!("Render job '{job_id}' tidak ditemukan")))
    }

    pub fn list_jobs(&self, limit: usize) -> QuoteResult<Vec<QuoteRenderJob>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, project_id, quote_item_id, status, progress, current_step,
                    output_path, voice_path, subtitle_path, visual_path, music_path,
                    error_message, retry_count, started_at, completed_at, created_at, updated_at
             FROM quote_render_jobs ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.clamp(1, 200) as i64], map_job_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_jobs_for_project(&self, project_id: &str) -> QuoteResult<Vec<QuoteRenderJob>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, project_id, quote_item_id, status, progress, current_step,
                    output_path, voice_path, subtitle_path, visual_path, music_path,
                    error_message, retry_count, started_at, completed_at, created_at, updated_at
             FROM quote_render_jobs WHERE project_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id], map_job_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_job_logs(&self, job_id: &str) -> QuoteResult<Vec<QuoteRenderLog>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, job_id, level, stage, message, created_at
             FROM quote_render_logs WHERE job_id = ?1 ORDER BY id ASC LIMIT 200",
        )?;
        let rows = stmt.query_map(params![job_id], |r| {
            Ok(QuoteRenderLog {
                id: r.get(0)?,
                job_id: r.get(1)?,
                level: r.get(2)?,
                stage: r.get(3)?,
                message: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_history(&self, limit: usize) -> QuoteResult<Vec<QuoteGenerationHistoryEntry>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, niche, theme, language, quote_hash, quote_text, output_path, status, created_at
             FROM quote_generation_history ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.clamp(1, 200) as i64], |r| {
            Ok(QuoteGenerationHistoryEntry {
                id: r.get(0)?,
                project_id: r.get(1)?,
                niche: r.get(2)?,
                theme: r.get(3)?,
                language: r.get(4)?,
                quote_hash: r.get(5)?,
                quote_text: r.get(6)?,
                output_path: r.get(7)?,
                status: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    // --- Template / Asset / Voice convenience wrappers ---

    pub fn list_templates(&self, category: Option<&str>) -> QuoteResult<Vec<QuoteTemplate>> {
        let conn = self.conn()?;
        QuoteTemplateService::list(&conn, category)
    }

    pub fn create_template(&self, tpl: &QuoteTemplate) -> QuoteResult<QuoteTemplate> {
        let conn = self.conn()?;
        QuoteTemplateService::create(&conn, tpl)
    }

    pub fn update_template(&self, tpl: &QuoteTemplate) -> QuoteResult<QuoteTemplate> {
        let conn = self.conn()?;
        QuoteTemplateService::update(&conn, tpl)
    }

    pub fn duplicate_template(&self, id: &str, new_name: Option<&str>) -> QuoteResult<QuoteTemplate> {
        let conn = self.conn()?;
        QuoteTemplateService::duplicate(&conn, id, new_name)
    }

    pub fn delete_template(&self, id: &str) -> QuoteResult<()> {
        let conn = self.conn()?;
        QuoteTemplateService::delete(&conn, id)
    }

    pub fn list_assets(&self, filter: Option<&str>) -> QuoteResult<Vec<QuoteAsset>> {
        let conn = self.conn()?;
        VisualAssetService::list_assets(&conn, filter)
    }

    pub fn import_visual(&self, raw_path: &str, category: &str, license: Option<&str>) -> QuoteResult<QuoteAsset> {
        let conn = self.conn()?;
        VisualAssetService::import_local_visual(&conn, &self.data_dir, None, raw_path, category, license)
    }

    pub fn generate_niche_video_asset(
        &self,
        niche: &str,
        visual_style: &str,
        video_ratio: &str,
        duration_s: u32,
    ) -> QuoteResult<QuoteAsset> {
        let conn = self.conn()?;
        let ratio = VideoRatio::from_str_loose(video_ratio);
        VisualAssetService::generate_niche_video(
            &conn,
            &self.data_dir,
            &self.engine_dir,
            None,
            niche,
            visual_style,
            ratio,
            duration_s,
        )
    }

    pub fn import_music(&self, raw_path: &str, category: &str, license: Option<&str>) -> QuoteResult<QuoteAsset> {
        let conn = self.conn()?;
        MusicService::import_local_music(&conn, &self.data_dir, &self.engine_dir, raw_path, category, license)
    }

    pub fn delete_asset(&self, id: &str) -> QuoteResult<()> {
        let conn = self.conn()?;
        VisualAssetService::delete_asset(&conn, id)
    }

    pub fn list_voice_profiles(&self) -> QuoteResult<Vec<QuoteVoiceProfile>> {
        let conn = self.conn()?;
        VoiceOverService::list_profiles(&conn)
    }

    pub fn create_voice_profile(&self, profile: QuoteVoiceProfile) -> QuoteResult<QuoteVoiceProfile> {
        let conn = self.conn()?;
        VoiceOverService::create_profile(&conn, &self.data_dir, profile)
    }

    pub fn delete_voice_profile(&self, id: &str) -> QuoteResult<()> {
        let conn = self.conn()?;
        VoiceOverService::delete_profile(&conn, id)
    }

    pub async fn preview_voice(
        &self,
        text: &str,
        voice_preset: &str,
        speed: f32,
        pitch: i32,
    ) -> QuoteResult<String> {
        let preview_dir = self.data_dir.join("quote_work").join("voice_previews");
        let sample_text = if text.trim().is_empty() {
            "Konsistensi kecil setiap hari membawa perubahan besar dalam hidupmu."
        } else {
            text.trim()
        };
        let res = VoiceOverService::synthesize(
            &self.engine_dir,
            &preview_dir,
            sample_text,
            voice_preset,
            speed,
            pitch,
        )
        .await?;
        match res {
            Some(sv) => Ok(sv.file_path.to_string_lossy().to_string()),
            None => Err(QuoteError::Validation("Mode No voice tidak menghasilkan audio preview".into())),
        }
    }

    fn spawn_background_job(svc: Arc<Self>, job_id: String) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = svc.execute_job(&job_id, None).await;
            });
        } else {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async move {
                        let _ = svc.execute_job(&job_id, None).await;
                    });
                }
            });
        }
    }

    // --- Internal DB state helpers ---

    fn set_project_status(&self, project_id: &str, status: &str) -> QuoteResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE quote_projects SET status=?1, updated_at=?2 WHERE id=?3",
            params![status, utc_now_iso(), project_id],
        )?;
        Ok(())
    }

    fn update_job_state(
        &self,
        job_id: &str,
        status: JobStatus,
        progress: f32,
        step: &str,
        error: Option<&str>,
    ) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "UPDATE quote_render_jobs
                 SET status=?1, progress=?2, current_step=?3, error_message=?4, updated_at=?5
                 WHERE id=?6",
                params![status.as_str(), progress, step, error, utc_now_iso(), job_id],
            );
        }
    }

    fn set_job_intermediate(&self, job_id: &str, column: &str, path: &str) {
        if !matches!(column, "voice_path" | "subtitle_path" | "visual_path" | "music_path") {
            return;
        }
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                &format!("UPDATE quote_render_jobs SET {column}=?1, updated_at=?2 WHERE id=?3"),
                params![path, utc_now_iso(), job_id],
            );
        }
    }

    fn log_job(&self, job_id: &str, level: &str, stage: &str, message: &str) {
        if let Ok(conn) = self.conn() {
            let _ = conn.execute(
                "INSERT INTO quote_render_logs (job_id, level, stage, message, created_at)
                 VALUES (?1,?2,?3,?4,?5)",
                params![job_id, level, stage, message, utc_now_iso()],
            );
        }
    }
}

fn map_project_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<QuoteProject> {
    let meta_raw: String = r.get(13)?;
    let meta: Value = serde_json::from_str(&meta_raw).unwrap_or_else(|_| json!({}));
    Ok(QuoteProject {
        id: r.get(0)?,
        title: r.get(1)?,
        niche: r.get(2)?,
        theme: r.get(3)?,
        language: r.get(4)?,
        duration_s: r.get::<_, i64>(5)?.max(5) as u32,
        video_ratio: r.get(6)?,
        visual_style: r.get(7)?,
        voice_preset: r.get(8)?,
        subtitle_style: r.get(9)?,
        music_style: r.get(10)?,
        template_id: r.get(11)?,
        status: r.get(12)?,
        metadata_json: meta,
        created_at: r.get(14)?,
        updated_at: r.get(15)?,
    })
}

fn map_job_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<QuoteRenderJob> {
    Ok(QuoteRenderJob {
        id: r.get(0)?,
        batch_id: r.get(1)?,
        project_id: r.get(2)?,
        quote_item_id: r.get(3)?,
        status: r.get(4)?,
        progress: r.get(5)?,
        current_step: r.get(6)?,
        output_path: r.get(7)?,
        voice_path: r.get(8)?,
        subtitle_path: r.get(9)?,
        visual_path: r.get(10)?,
        music_path: r.get(11)?,
        error_message: r.get(12)?,
        retry_count: r.get::<_, i64>(13)?.max(0) as u32,
        started_at: r.get(14)?,
        completed_at: r.get(15)?,
        created_at: r.get(16)?,
        updated_at: r.get(17)?,
    })
}
