//! Central Manager & Async Orchestrator for AryoClip AI Thumbnail Generator.
//!
//! Coordinates:
//! - Non-blocking async generation with real-time `GenerationProgress` and cancellation
//! - SHA-256 input fingerprint caching to avoid redundant AI/render runs when inputs haven't changed
//! - Full persistence across `thumbnail_projects`, `thumbnail_variations`, `thumbnail_templates`, and `thumbnail_assets`
//! - Interactive editor live preview rendering, variation saving, asset management, and multi-resolution export.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use base64::Engine as _;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::thumbnail::ai_provider::{
    load_active_provider_config, OpenAiCompatThumbnailLlm, ThumbnailImageProvider,
    ThumbnailLlmProvider, UnifiedThumbnailImageProvider,
};
use crate::thumbnail::frame_extractor::{
    encode_preview_jpeg_data_url, extract_candidate_frames, extract_frame_at_timestamp,
    list_available_clips, load_clip_context, probe_video_dimensions, score_image_frame,
};
use crate::thumbnail::migrations::{open_db, run_migrations};
use crate::thumbnail::models::{
    CandidateFrame, ClipContext, DesignConfig, ExportOptions, ExportResult,
    GenerateThumbnailRequest, GenerationProgress, NicheId, PresetSummary, QualityReport,
    ThumbnailAsset, ThumbnailProject, ThumbnailProjectBundle, ThumbnailTemplate,
    ThumbnailVariation, VariationType,
};
use crate::thumbnail::presets::list_preset_summaries;
use crate::thumbnail::renderer::{
    encode_rgba_to_data_url, render_thumbnail, save_rendered_image,
};
use crate::thumbnail::typography::FontRegistry;
use crate::thumbnail::variations::build_variation_design;
use crate::thumbnail::{resolve_db_path, utc_now_iso, ThumbnailError, ThumbnailResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePreviewResponse {
    pub image_data_url: String,
    pub width: u32,
    pub height: u32,
    pub quality_report: QualityReport,
}

pub struct ThumbnailManager {
    data_dir: PathBuf,
    db_path: PathBuf,
    engine_dir: PathBuf,
    work_dir: PathBuf,
    fonts: Arc<FontRegistry>,
    progress: Arc<RwLock<GenerationProgress>>,
    cancel_flag: Arc<AtomicBool>,
    gen_lock: Arc<Mutex<()>>,
}

impl ThumbnailManager {
    pub fn new(data_dir: PathBuf, engine_dir: PathBuf) -> ThumbnailResult<Self> {
        fs::create_dir_all(&data_dir)?;
        let work_dir = data_dir.join("thumbnails");
        fs::create_dir_all(&work_dir)?;

        let db_path = resolve_db_path(&data_dir);
        let mut conn = open_db(&db_path)?;
        run_migrations(&mut conn)?;

        let fonts = Arc::new(FontRegistry::load(&engine_dir)?);
        let idle = GenerationProgress {
            job_id: String::new(),
            video_id: String::new(),
            status: "idle".into(),
            percent: 0,
            stage: "idle".into(),
            detail: String::new(),
            project_id: None,
            error: None,
        };

        Ok(Self {
            data_dir,
            db_path,
            engine_dir,
            work_dir,
            fonts,
            progress: Arc::new(RwLock::new(idle)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            gen_lock: Arc::new(Mutex::new(())),
        })
    }

    pub fn db(&self) -> ThumbnailResult<Connection> {
        open_db(&self.db_path)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn list_presets(&self) -> Vec<PresetSummary> {
        list_preset_summaries()
    }

    pub fn list_fonts(&self) -> Vec<String> {
        self.fonts.available_families()
    }

    pub fn list_clips(&self, limit: usize) -> ThumbnailResult<Vec<ClipContext>> {
        let conn = self.db()?;
        list_available_clips(&conn, limit)
    }

    fn refresh_ctx_dimensions(&self, ctx: &mut ClipContext) {
        if let Some((w, h)) = probe_video_dimensions(Path::new(&ctx.video_path), &self.engine_dir) {
            ctx.source_width = w;
            ctx.source_height = h;
        }
    }

    pub fn get_clip_context(&self, video_id: &str) -> ThumbnailResult<ClipContext> {
        let conn = self.db()?;
        let mut ctx = load_clip_context(&conn, video_id)?;
        drop(conn);
        self.refresh_ctx_dimensions(&mut ctx);
        Ok(ctx)
    }

    pub fn get_progress(&self) -> GenerationProgress {
        self.progress
            .read()
            .map(|g| g.clone())
            .unwrap_or(GenerationProgress {
                job_id: String::new(),
                video_id: String::new(),
                status: "idle".into(),
                percent: 0,
                stage: "idle".into(),
                detail: String::new(),
                project_id: None,
                error: None,
            })
    }

    pub fn cancel_generation(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        if let Ok(mut p) = self.progress.write() {
            if p.status == "running" {
                p.status = "cancelled".into();
                p.stage = "cancelled".into();
                p.detail = "Membatalkan pembuatan thumbnail…".into();
            }
        }
    }

    fn update_progress(
        &self,
        job_id: &str,
        video_id: &str,
        status: &str,
        percent: u8,
        stage: &str,
        detail: impl Into<String>,
        project_id: Option<String>,
        error: Option<String>,
    ) {
        if let Ok(mut p) = self.progress.write() {
            p.job_id = job_id.to_string();
            p.video_id = video_id.to_string();
            p.status = status.to_string();
            p.percent = percent;
            p.stage = stage.to_string();
            p.detail = detail.into();
            p.project_id = project_id;
            p.error = error;
        }
    }

    fn check_cancel(&self) -> ThumbnailResult<()> {
        if self.cancel_flag.load(Ordering::Relaxed) {
            return Err(ThumbnailError::Cancelled);
        }
        Ok(())
    }

    /// Computes a deterministic SHA-256 cache key for `(video_id, niche, hint, target_variation, use_ai_img, video_dims)`.
    fn compute_cache_key(
        &self,
        req: &GenerateThumbnailRequest,
        clip_title: &str,
        video_w: u32,
        video_h: u32,
        format: &str,
    ) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"v2_auto_aspect|");
        hasher.update(req.video_id.trim().as_bytes());
        hasher.update(b"|");
        hasher.update(req.niche.as_deref().unwrap_or("auto").trim().as_bytes());
        hasher.update(b"|");
        hasher.update(req.custom_headline_hint.as_deref().unwrap_or("").trim().as_bytes());
        hasher.update(b"|");
        hasher.update(req.target_variation.as_deref().unwrap_or("all").trim().as_bytes());
        hasher.update(b"|");
        hasher.update(if req.use_ai_image_provider { b"1" } else { b"0" });
        hasher.update(b"|");
        hasher.update(clip_title.as_bytes());
        hasher.update(format!("|{video_w}x{video_h}|{format}").as_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// Launches non-blocking background generation on Tokio and returns initial `GenerationProgress`.
    pub fn start_generation_async(
        self: &Arc<Self>,
        req: GenerateThumbnailRequest,
    ) -> ThumbnailResult<GenerationProgress> {
        if req.video_id.trim().is_empty() {
            return Err(ThumbnailError::Validation(
                "Pilih video hasil clipping terlebih dahulu".into(),
            ));
        }

        let job_id = Uuid::new_v4().to_string();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.update_progress(
            &job_id,
            &req.video_id,
            "running",
            5,
            "initializing",
            "Membaca metadata video & transkrip…",
            req.project_id.clone(),
            None,
        );

        let mgr = Arc::clone(self);
        let jid = job_id.clone();
        tokio::spawn(async move {
            if let Err(err) = mgr.execute_generation_pipeline(&jid, req.clone()).await {
                let is_cancel = matches!(err, ThumbnailError::Cancelled);
                mgr.update_progress(
                    &jid,
                    &req.video_id,
                    if is_cancel { "cancelled" } else { "failed" },
                    0,
                    if is_cancel { "cancelled" } else { "failed" },
                    if is_cancel {
                        "Proses pembuatan thumbnail dibatalkan.".to_string()
                    } else {
                        err.to_string()
                    },
                    req.project_id,
                    if is_cancel { None } else { Some(err.to_string()) },
                );
            }
        });

        Ok(self.get_progress())
    }

    /// Synchronous/awaitable full generation pipeline (used both by `start_generation_async` and direct invoke/tests).
    pub async fn execute_generation_pipeline(
        &self,
        job_id: &str,
        req: GenerateThumbnailRequest,
    ) -> ThumbnailResult<ThumbnailProjectBundle> {
        let (clip_ctx, active_ai_cfg, cached_proj_id) = {
            let _guard = self.gen_lock.lock().ok();
            let conn = self.db()?;
            let mut ctx = load_clip_context(&conn, &req.video_id)?;
            self.refresh_ctx_dimensions(&mut ctx);
            let ai_cfg = load_active_provider_config(&conn);

            let cached = if !req.force_regenerate
                && req.target_variation.is_none()
                && req.project_id.is_none()
            {
                let ckey = self.compute_cache_key(
                    &req,
                    &ctx.hook_title,
                    ctx.source_width,
                    ctx.source_height,
                    &ctx.format,
                );
                conn.query_row(
                    "SELECT c.project_id FROM thumbnail_generation_cache c
                     JOIN thumbnail_projects p ON p.id = c.project_id
                     WHERE c.cache_key = ?1 AND p.status IN ('ready', 'exported')",
                    params![ckey],
                    |r| r.get::<_, String>(0),
                )
                .ok()
            } else {
                None
            };
            (ctx, ai_cfg, cached)
        };

        if let Some(pid) = cached_proj_id {
            if let Ok(mut bundle) = self.get_project_bundle(&pid) {
                if !bundle.variations.is_empty() {
                    bundle.from_cache = true;
                    self.update_progress(
                        job_id,
                        &req.video_id,
                        "completed",
                        100,
                        "completed",
                        "Memuat hasil thumbnail dari cache (input tidak berubah).",
                        Some(pid),
                        None,
                    );
                    return Ok(bundle);
                }
            }
        }

        self.check_cancel()?;

        // Create or reuse project row
        let project_id = req
            .project_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let proj_dir = self.work_dir.join(&project_id);
        fs::create_dir_all(&proj_dir)?;

        let requested_niche = req
            .niche
            .as_deref()
            .filter(|s| !s.trim().is_empty() && *s != "auto")
            .map(NicheId::from_str_lossy);

        {
            let conn = self.db()?;
            let now = utc_now_iso();
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM thumbnail_projects WHERE id = ?1",
                    params![project_id],
                    |r| r.get(0),
                )
                .ok();
            if exists.is_none() {
                conn.execute(
                    "INSERT INTO thumbnail_projects (id, video_id, title, niche, status, metadata_json, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 'generating', '{}', ?5, ?6)",
                    params![
                        project_id,
                        clip_ctx.clip_id,
                        clip_ctx.hook_title,
                        requested_niche.unwrap_or(NicheId::Podcast).as_str(),
                        now,
                        now
                    ],
                )?;
            } else {
                conn.execute(
                    "UPDATE thumbnail_projects SET status = 'generating', updated_at = ?1 WHERE id = ?2",
                    params![now, project_id],
                )?;
            }
        }

        // Step 2: Extract candidate frames in blocking thread pool so Tokio stays responsive
        self.update_progress(
            job_id,
            &req.video_id,
            "running",
            22,
            "extracting_frames",
            "Mengekstrak & menilai ketajaman kandidat frame terbaik dari video…",
            Some(project_id.clone()),
            None,
        );
        self.check_cancel()?;

        let ctx_for_frames = clip_ctx.clone();
        let eng_dir = self.engine_dir.clone();
        let frames_dir = proj_dir.join("frames");
        let candidates = tokio::task::spawn_blocking(move || {
            extract_candidate_frames(&ctx_for_frames, &eng_dir, &frames_dir, 5)
        })
        .await
        .map_err(|e| ThumbnailError::Media(format!("Task join error: {e}")))??;

        self.check_cancel()?;

        // Save frame candidates in `thumbnail_assets` (idempotent cleanup of old auto frame_candidate rows)
        {
            let conn = self.db()?;
            let now = utc_now_iso();
            conn.execute(
                "DELETE FROM thumbnail_assets WHERE project_id = ?1 AND asset_type = 'frame_candidate'",
                params![project_id],
            )?;
            for cand in &candidates {
                let meta = serde_json::json!({
                    "timestamp_s": cand.timestamp_s,
                    "sharpness_score": cand.sharpness_score,
                    "brightness_score": cand.brightness_score,
                    "contrast_score": cand.contrast_score,
                    "face_present": cand.face_present,
                    "focal_x": cand.focal_x,
                    "focal_y": cand.focal_y,
                    "total_score": cand.total_score
                });
                conn.execute(
                    "INSERT INTO thumbnail_assets (id, project_id, asset_type, asset_path, metadata, created_at)
                     VALUES (?1, ?2, 'frame_candidate', ?3, ?4, ?5)",
                    params![
                        Uuid::new_v4().to_string(),
                        project_id,
                        cand.image_path,
                        meta.to_string(),
                        now
                    ],
                )?;
            }
        }

        // Step 3: AI Concept, Niche & Headline Ideation
        self.update_progress(
            job_id,
            &req.video_id,
            "running",
            48,
            "ai_ideation",
            format!(
                "AI ({}) menganalisis konteks, headline & 3 konsep visual…",
                active_ai_cfg.label
            ),
            Some(project_id.clone()),
            None,
        );

        let llm = OpenAiCompatThumbnailLlm::new(active_ai_cfg.clone());
        let analysis = llm
            .analyze_and_ideate(
                &clip_ctx,
                requested_niche,
                req.custom_headline_hint.as_deref(),
                &candidates,
                &self.cancel_flag,
            )
            .await?;

        self.check_cancel()?;

        let final_niche = requested_niche.unwrap_or(analysis.detected_niche);
        let img_provider = UnifiedThumbnailImageProvider::new(active_ai_cfg);

        // Determine which variations to build (all 3, or targeted single variation regeneration)
        let target_types: Vec<VariationType> = if let Some(ref tv) = req.target_variation {
            vec![VariationType::from_str_lossy(tv)]
        } else {
            VariationType::all().to_vec()
        };

        // Step 4: Render each variation (optionally calling AI image provider when requested)
        let mut rendered_records = Vec::new();
        for (i, vtype) in target_types.iter().copied().enumerate() {
            self.check_cancel()?;
            let pct = 62 + ((i as u8 * 30) / target_types.len().max(1) as u8);
            self.update_progress(
                job_id,
                &req.video_id,
                "running",
                pct,
                "rendering_variations",
                format!("Menyusun komposisi & tipografi {}…", vtype.label()),
                Some(project_id.clone()),
                None,
            );

            let concept = analysis
                .concepts
                .iter()
                .find(|c| c.variation_type == vtype)
                .or_else(|| analysis.concepts.first())
                .cloned()
                .ok_or_else(|| ThumbnailError::Validation("Konsep AI kosong".into()))?;

            let chosen_frame = candidates
                .get(concept.recommended_frame_index)
                .or_else(|| candidates.first())
                .ok_or_else(|| ThumbnailError::Media("Tidak ada frame tersedia".into()))?
                .clone();

            let (bg_override, img_source, prov_note) = if req.use_ai_image_provider {
                let ai_bg_out = proj_dir.join(format!("ai_bg_{}.png", vtype.as_str()));
                let outcome = img_provider
                    .compose_or_enhance_visual(
                        &concept.ai_image_prompt,
                        Some(Path::new(&chosen_frame.image_path)),
                        &ai_bg_out,
                        &self.cancel_flag,
                    )
                    .await?;
                (outcome.image_path, outcome.source_kind, outcome.provider_note)
            } else {
                (
                    None,
                    "video_frame_enhanced".to_string(),
                    "Studio Frame Compositor aktif pada frame asli video (identitas subjek asli 100% terjaga).".to_string(),
                )
            };

            let mut design_cfg = build_variation_design(
                final_niche,
                vtype,
                &analysis,
                &concept,
                &chosen_frame,
                Some(&clip_ctx),
                bg_override.as_deref(),
                &img_source,
                &prov_note,
            );

            let fonts_ref = Arc::clone(&self.fonts);
            let ctx_clone = clip_ctx.clone();
            let cfg_for_render = design_cfg.clone();
            let var_img_path = proj_dir.join(format!("var_{}_{}.jpg", vtype.as_str(), Uuid::new_v4()));
            let var_img_path_cl = var_img_path.clone();

            let qc_report = tokio::task::spawn_blocking(move || -> ThumbnailResult<QualityReport> {
                let out = render_thumbnail(
                    &cfg_for_render,
                    cfg_for_render.canvas_width,
                    cfg_for_render.canvas_height,
                    &fonts_ref,
                    Some(&ctx_clone),
                )?;
                save_rendered_image(&out.image, &var_img_path_cl, "jpg", 95)?;
                Ok(out.quality_report)
            })
            .await
            .map_err(|e| ThumbnailError::Media(format!("Render join error: {e}")))??;

            design_cfg.quality_report = Some(qc_report);
            rendered_records.push((vtype, var_img_path, design_cfg, concept.ai_image_prompt));
        }

        // Step 5: Persist variations + project metadata atomically in SQLite
        {
            let mut conn = self.db()?;
            let now = utc_now_iso();
            let tx = conn.transaction()?;

            if req.target_variation.is_some() {
                for (vt, _, _, _) in &rendered_records {
                    tx.execute(
                        "DELETE FROM thumbnail_variations WHERE project_id = ?1 AND variation_type = ?2",
                        params![project_id, vt.as_str()],
                    )?;
                }
            } else {
                tx.execute(
                    "DELETE FROM thumbnail_variations WHERE project_id = ?1",
                    params![project_id],
                )?;
            }

            // Pick highest-scoring variation (or first) as default selected if none currently selected
            let has_selected: bool = tx
                .query_row(
                    "SELECT COUNT(1) FROM thumbnail_variations WHERE project_id = ?1 AND is_selected = 1",
                    params![project_id],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;

            let best_idx = rendered_records
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, _, cfg, _))| {
                    cfg.quality_report.as_ref().map(|q| q.overall_score).unwrap_or(0)
                })
                .map(|(idx, _)| idx)
                .unwrap_or(0);

            for (idx, (vt, img_path, dcfg, prompt)) in rendered_records.iter().enumerate() {
                let is_sel = if !has_selected && idx == best_idx { 1 } else { 0 };
                let cfg_str = serde_json::to_string(dcfg)?;
                tx.execute(
                    "INSERT INTO thumbnail_variations
                        (id, project_id, variation_type, image_path, design_config, ai_prompt, is_selected, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        Uuid::new_v4().to_string(),
                        project_id,
                        vt.as_str(),
                        img_path.to_string_lossy().to_string(),
                        cfg_str,
                        prompt,
                        is_sel,
                        now
                    ],
                )?;
            }

            let meta_json = serde_json::json!({
                "ai_mode": analysis.ai_mode,
                "provider_used": analysis.provider_used,
                "model_used": analysis.model_used,
                "core_hook_summary": analysis.core_hook_summary,
                "target_emotion": analysis.target_emotion,
                "headline_alternatives": analysis.headline_alternatives,
            });

            tx.execute(
                "UPDATE thumbnail_projects
                 SET niche = ?1, status = 'ready', metadata_json = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![final_niche.as_str(), meta_json.to_string(), now, project_id],
            )?;

            if req.target_variation.is_none() {
                let ckey = self.compute_cache_key(
                    &req,
                    &clip_ctx.hook_title,
                    clip_ctx.source_width,
                    clip_ctx.source_height,
                    &clip_ctx.format,
                );
                tx.execute(
                    "INSERT OR REPLACE INTO thumbnail_generation_cache (cache_key, project_id, created_at)
                     VALUES (?1, ?2, ?3)",
                    params![ckey, project_id, now],
                )?;
            }

            tx.commit()?;
        }

        let bundle = self.get_project_bundle(&project_id)?;
        self.update_progress(
            job_id,
            &req.video_id,
            "completed",
            100,
            "completed",
            "3 variasi thumbnail profesional siap direview & diedit!",
            Some(project_id),
            None,
        );
        Ok(bundle)
    }

    pub fn list_projects(&self, limit: usize) -> ThumbnailResult<Vec<ThumbnailProject>> {
        let conn = self.db()?;
        let mut stmt = conn.prepare(
            "SELECT id, video_id, title, niche, status, metadata_json, created_at, updated_at
             FROM thumbnail_projects
             ORDER BY updated_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                let meta_str: String = r.get(5)?;
                Ok(ThumbnailProject {
                    id: r.get(0)?,
                    video_id: r.get(1)?,
                    title: r.get(2)?,
                    niche: r.get(3)?,
                    status: r.get(4)?,
                    metadata_json: serde_json::from_str(&meta_str).unwrap_or_else(|_| serde_json::json!({})),
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn get_project_bundle(&self, project_id: &str) -> ThumbnailResult<ThumbnailProjectBundle> {
        let conn = self.db()?;
        let project = conn
            .query_row(
                "SELECT id, video_id, title, niche, status, metadata_json, created_at, updated_at
                 FROM thumbnail_projects WHERE id = ?1",
                params![project_id],
                |r| {
                    let meta_str: String = r.get(5)?;
                    Ok(ThumbnailProject {
                        id: r.get(0)?,
                        video_id: r.get(1)?,
                        title: r.get(2)?,
                        niche: r.get(3)?,
                        status: r.get(4)?,
                        metadata_json: serde_json::from_str(&meta_str)
                            .unwrap_or_else(|_| serde_json::json!({})),
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                },
            )
            .map_err(|_| ThumbnailError::NotFound(format!("Proyek thumbnail '{project_id}' tidak ditemukan")))?;

        let clip_context = load_clip_context(&conn, &project.video_id).ok();

        let mut vstmt = conn.prepare(
            "SELECT id, project_id, variation_type, image_path, design_config, ai_prompt, is_selected, created_at
             FROM thumbnail_variations
             WHERE project_id = ?1
             ORDER BY CASE variation_type
                WHEN 'cinematic_professional' THEN 0
                WHEN 'bold_viral_style' THEN 1
                WHEN 'minimalist_premium' THEN 2
                ELSE 3 END, created_at ASC",
        )?;
        let variations: Vec<ThumbnailVariation> = vstmt
            .query_map(params![project_id], |r| {
                let img_path: String = r.get(3)?;
                let cfg_str: String = r.get(4)?;
                let cfg: DesignConfig = serde_json::from_str(&cfg_str).unwrap_or_default();
                let data_url = read_file_as_data_url(&img_path);
                Ok(ThumbnailVariation {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    variation_type: r.get(2)?,
                    image_path: img_path,
                    image_data_url: data_url,
                    design_config: cfg,
                    ai_prompt: r.get(5)?,
                    is_selected: r.get::<_, i64>(6)? != 0,
                    created_at: r.get(7)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();

        let mut astmt = conn.prepare(
            "SELECT id, project_id, asset_type, asset_path, metadata, created_at
             FROM thumbnail_assets WHERE project_id = ?1 ORDER BY created_at ASC",
        )?;
        let assets: Vec<ThumbnailAsset> = astmt
            .query_map(params![project_id], |r| {
                let p: String = r.get(3)?;
                let m: String = r.get(4)?;
                Ok(ThumbnailAsset {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    asset_type: r.get(2)?,
                    asset_data_url: read_file_thumbnail_data_url(&p, 360),
                    asset_path: p,
                    metadata: serde_json::from_str(&m).unwrap_or_else(|_| serde_json::json!({})),
                    created_at: r.get(5)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();

        let mut candidate_frames = Vec::new();
        for (idx, a) in assets
            .iter()
            .filter(|a| a.asset_type == "frame_candidate")
            .enumerate()
        {
            candidate_frames.push(CandidateFrame {
                index: idx,
                timestamp_s: a.metadata.get("timestamp_s").and_then(|v| v.as_f64()).unwrap_or(0.0),
                image_path: a.asset_path.clone(),
                image_data_url: a.asset_data_url.clone(),
                sharpness_score: a.metadata.get("sharpness_score").and_then(|v| v.as_f64()).unwrap_or(70.0) as f32,
                brightness_score: a.metadata.get("brightness_score").and_then(|v| v.as_f64()).unwrap_or(75.0) as f32,
                contrast_score: a.metadata.get("contrast_score").and_then(|v| v.as_f64()).unwrap_or(70.0) as f32,
                face_present: a.metadata.get("face_present").and_then(|v| v.as_bool()).unwrap_or(false),
                focal_x: a.metadata.get("focal_x").and_then(|v| v.as_f64()).unwrap_or(0.58) as f32,
                focal_y: a.metadata.get("focal_y").and_then(|v| v.as_f64()).unwrap_or(0.42) as f32,
                total_score: a.metadata.get("total_score").and_then(|v| v.as_f64()).unwrap_or(75.0) as f32,
            });
        }

        Ok(ThumbnailProjectBundle {
            project,
            clip_context,
            variations,
            assets,
            candidate_frames,
            from_cache: false,
        })
    }

    pub fn get_latest_project_for_video(
        &self,
        video_id: &str,
    ) -> ThumbnailResult<Option<ThumbnailProjectBundle>> {
        let conn = self.db()?;
        let pid_opt: Option<String> = conn
            .query_row(
                "SELECT id FROM thumbnail_projects WHERE video_id = ?1 ORDER BY updated_at DESC LIMIT 1",
                params![video_id],
                |r| r.get(0),
            )
            .ok();
        match pid_opt {
            Some(pid) => Ok(Some(self.get_project_bundle(&pid)?)),
            None => Ok(None),
        }
    }

    pub fn rename_project(&self, project_id: &str, new_title: &str) -> ThumbnailResult<()> {
        let title = new_title.trim();
        if title.is_empty() {
            return Err(ThumbnailError::Validation("Nama proyek tidak boleh kosong".into()));
        }
        let conn = self.db()?;
        conn.execute(
            "UPDATE thumbnail_projects SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title, utc_now_iso(), project_id],
        )?;
        Ok(())
    }

    /// Renders a live preview image + 9-point QC report from any edited `DesignConfig`.
    pub fn render_preview_design(
        &self,
        config: &DesignConfig,
        preview_width: Option<u32>,
    ) -> ThumbnailResult<LivePreviewResponse> {
        let base_w = config.canvas_width.clamp(320, 3840);
        let base_h = config.canvas_height.clamp(180, 3840);
        let pw = preview_width.unwrap_or(1280).clamp(480, 1920);
        let ph = ((pw as f32 * (base_h as f32 / base_w as f32)).round() as u32).max(270);

        let rendered = render_thumbnail(config, pw, ph, &self.fonts, None)?;
        let data_url = encode_rgba_to_data_url(&rendered.image, 88)?;
        Ok(LivePreviewResponse {
            image_data_url: data_url,
            width: pw,
            height: ph,
            quality_report: rendered.quality_report,
        })
    }

    /// Saves an edited variation's `DesignConfig`, renders its crisp 1280x720 image, runs QC,
    /// marks it as selected, and optionally attaches to `clips.thumb_path`.
    pub fn save_variation_design(
        &self,
        variation_id: &str,
        mut config: DesignConfig,
        select_variation: bool,
        sync_to_clip: bool,
    ) -> ThumbnailResult<ThumbnailVariation> {
        let mut conn = self.db()?;
        let (project_id, var_type, old_path, video_id): (String, String, String, String) = conn
            .query_row(
                "SELECT v.project_id, v.variation_type, v.image_path, p.video_id
                 FROM thumbnail_variations v
                 JOIN thumbnail_projects p ON p.id = v.project_id
                 WHERE v.id = ?1",
                params![variation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| ThumbnailError::NotFound("Variasi thumbnail tidak ditemukan".into()))?;

        let clip_ctx = load_clip_context(&conn, &video_id).ok();
        let out_w = config.canvas_width.clamp(640, 3840);
        let out_h = config.canvas_height.clamp(360, 3840);

        let rendered = render_thumbnail(&config, out_w, out_h, &self.fonts, clip_ctx.as_ref())?;
        config.quality_report = Some(rendered.quality_report);

        let proj_dir = self.work_dir.join(&project_id);
        fs::create_dir_all(&proj_dir)?;
        let out_path = if !old_path.is_empty() {
            PathBuf::from(&old_path)
        } else {
            proj_dir.join(format!("var_{var_type}_edited.jpg"))
        };
        save_rendered_image(&rendered.image, &out_path, "jpg", 95)?;

        let now = utc_now_iso();
        let cfg_json = serde_json::to_string(&config)?;
        let tx = conn.transaction()?;
        if select_variation {
            tx.execute(
                "UPDATE thumbnail_variations SET is_selected = 0 WHERE project_id = ?1",
                params![project_id],
            )?;
        }
        tx.execute(
            "UPDATE thumbnail_variations
             SET image_path = ?1, design_config = ?2, is_selected = CASE WHEN ?3 = 1 THEN 1 ELSE is_selected END
             WHERE id = ?4",
            params![
                out_path.to_string_lossy().to_string(),
                cfg_json,
                if select_variation { 1 } else { 0 },
                variation_id
            ],
        )?;
        tx.execute(
            "UPDATE thumbnail_projects SET updated_at = ?1 WHERE id = ?2",
            params![now, project_id],
        )?;
        if sync_to_clip {
            let _ = tx.execute(
                "UPDATE clips SET thumb_path = ?1, updated_at = ?2 WHERE id = ?3",
                params![out_path.to_string_lossy().to_string(), now, video_id],
            );
        }
        tx.commit()?;

        let data_url = encode_rgba_to_data_url(&rendered.image, 90).ok();
        Ok(ThumbnailVariation {
            id: variation_id.to_string(),
            project_id,
            variation_type: var_type,
            image_path: out_path.to_string_lossy().to_string(),
            image_data_url: data_url,
            design_config: config,
            ai_prompt: String::new(),
            is_selected: select_variation,
            created_at: now,
        })
    }

    pub fn select_variation(&self, variation_id: &str) -> ThumbnailResult<()> {
        let mut conn = self.db()?;
        let (project_id, img_path, video_id): (String, String, String) = conn
            .query_row(
                "SELECT v.project_id, v.image_path, p.video_id
                 FROM thumbnail_variations v
                 JOIN thumbnail_projects p ON p.id = v.project_id
                 WHERE v.id = ?1",
                params![variation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| ThumbnailError::NotFound("Variasi tidak ditemukan".into()))?;

        let now = utc_now_iso();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE thumbnail_variations SET is_selected = 0 WHERE project_id = ?1",
            params![project_id],
        )?;
        tx.execute(
            "UPDATE thumbnail_variations SET is_selected = 1 WHERE id = ?1",
            params![variation_id],
        )?;
        if !img_path.is_empty() && Path::new(&img_path).is_file() {
            let _ = tx.execute(
                "UPDATE clips SET thumb_path = ?1, updated_at = ?2 WHERE id = ?3",
                params![img_path, now, video_id],
            );
        }
        tx.commit()?;
        Ok(())
    }

    /// Imports an uploaded/local image into `thumbnail_assets` (`custom_background`, `subject_image`, `overlay`).
    pub fn add_project_asset(
        &self,
        project_id: &str,
        asset_type: &str,
        source_file_path: &str,
    ) -> ThumbnailResult<ThumbnailAsset> {
        let valid_types = ["custom_background", "subject_image", "overlay"];
        if !valid_types.contains(&asset_type) {
            return Err(ThumbnailError::Validation(format!(
                "Tipe aset tidak didukung: {asset_type}"
            )));
        }
        let src = Path::new(source_file_path);
        if !src.is_file() {
            return Err(ThumbnailError::NotFound(format!(
                "File gambar tidak ditemukan: {source_file_path}"
            )));
        }
        let img = image::open(src)?;
        let (w, h) = (img.width(), img.height());

        let asset_id = Uuid::new_v4().to_string();
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let safe_ext = if ["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) {
            ext
        } else {
            "png".into()
        };

        let assets_dir = self.work_dir.join(project_id).join("assets");
        fs::create_dir_all(&assets_dir)?;
        let dst = assets_dir.join(format!("{asset_type}_{asset_id}.{safe_ext}"));
        fs::copy(src, &dst)?;

        let meta = serde_json::json!({
            "width": w,
            "height": h,
            "original_name": src.file_name().and_then(|n| n.to_str()).unwrap_or("image")
        });
        let now = utc_now_iso();
        let conn = self.db()?;
        conn.execute(
            "INSERT INTO thumbnail_assets (id, project_id, asset_type, asset_path, metadata, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                asset_id,
                project_id,
                asset_type,
                dst.to_string_lossy().to_string(),
                meta.to_string(),
                now
            ],
        )?;

        Ok(ThumbnailAsset {
            id: asset_id,
            project_id: project_id.to_string(),
            asset_type: asset_type.to_string(),
            asset_data_url: encode_preview_jpeg_data_url(&img, 420),
            asset_path: dst.to_string_lossy().to_string(),
            metadata: meta,
            created_at: now,
        })
    }

    /// Extracts a custom video frame at `timestamp_s` and registers it as a `frame_candidate` asset.
    pub fn extract_custom_frame(
        &self,
        project_id: &str,
        timestamp_s: f64,
    ) -> ThumbnailResult<CandidateFrame> {
        let conn = self.db()?;
        let video_id: String = conn
            .query_row(
                "SELECT video_id FROM thumbnail_projects WHERE id = ?1",
                params![project_id],
                |r| r.get(0),
            )
            .map_err(|_| ThumbnailError::NotFound("Proyek tidak ditemukan".into()))?;
        let ctx = load_clip_context(&conn, &video_id)?;
        let out_path = self
            .work_dir
            .join(project_id)
            .join("frames")
            .join(format!("custom_frame_{:.0}ms.jpg", timestamp_s * 1000.0));

        let cand = extract_frame_at_timestamp(
            Path::new(&ctx.video_path),
            timestamp_s,
            &self.engine_dir,
            &out_path,
        )?;
        let meta = serde_json::json!({
            "timestamp_s": cand.timestamp_s,
            "sharpness_score": cand.sharpness_score,
            "brightness_score": cand.brightness_score,
            "contrast_score": cand.contrast_score,
            "face_present": cand.face_present,
            "focal_x": cand.focal_x,
            "focal_y": cand.focal_y,
            "total_score": cand.total_score
        });
        conn.execute(
            "INSERT INTO thumbnail_assets (id, project_id, asset_type, asset_path, metadata, created_at)
             VALUES (?1, ?2, 'frame_candidate', ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                project_id,
                cand.image_path,
                meta.to_string(),
                utc_now_iso()
            ],
        )?;
        Ok(cand)
    }

    pub async fn generate_headlines_for_video(
        &self,
        video_id: &str,
        niche: &str,
        hint: Option<String>,
    ) -> ThumbnailResult<Vec<String>> {
        let (ctx, ai_cfg) = {
            let conn = self.db()?;
            (
                load_clip_context(&conn, video_id)?,
                load_active_provider_config(&conn),
            )
        };
        let llm = OpenAiCompatThumbnailLlm::new(ai_cfg);
        let flag = AtomicBool::new(false);
        llm.generate_headlines(&ctx, NicheId::from_str_lossy(niche), hint.as_deref(), &flag)
            .await
    }

    pub fn list_templates(&self, niche: Option<&str>) -> ThumbnailResult<Vec<ThumbnailTemplate>> {
        let conn = self.db()?;
        let sql = if niche.is_some() {
            "SELECT id, name, niche, template_config, preview_path, is_active, created_at
             FROM thumbnail_templates WHERE is_active = 1 AND niche = ?1 ORDER BY created_at DESC"
        } else {
            "SELECT id, name, niche, template_config, preview_path, is_active, created_at
             FROM thumbnail_templates WHERE is_active = 1 ORDER BY niche ASC, created_at DESC"
        };
        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<ThumbnailTemplate> {
            let cfg_s: String = r.get(3)?;
            Ok(ThumbnailTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                niche: r.get(2)?,
                template_config: serde_json::from_str(&cfg_s).unwrap_or_default(),
                preview_path: r.get(4)?,
                is_active: r.get::<_, i64>(5)? != 0,
                created_at: r.get(6)?,
            })
        };
        let out: Vec<ThumbnailTemplate> = if let Some(n) = niche {
            stmt.query_map(params![n], mapper)?.filter_map(Result::ok).collect()
        } else {
            stmt.query_map([], mapper)?.filter_map(Result::ok).collect()
        };
        Ok(out)
    }

    pub fn save_custom_template(
        &self,
        name: &str,
        niche: &str,
        mut config: DesignConfig,
    ) -> ThumbnailResult<ThumbnailTemplate> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(ThumbnailError::Validation("Nama template wajib diisi".into()));
        }
        // Clear clip-specific file paths so the template stays reusable across any video
        config.background_image_path.clear();
        config.image_layers.clear();
        config.quality_report = None;

        let id = Uuid::new_v4().to_string();
        let now = utc_now_iso();
        let cfg_str = serde_json::to_string(&config)?;
        let conn = self.db()?;
        conn.execute(
            "INSERT INTO thumbnail_templates (id, name, niche, template_config, preview_path, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4, '', 1, ?5)",
            params![id, clean_name, niche, cfg_str, now],
        )?;

        Ok(ThumbnailTemplate {
            id,
            name: clean_name.to_string(),
            niche: niche.to_string(),
            template_config: config,
            preview_path: String::new(),
            is_active: true,
            created_at: now,
        })
    }

    /// Exports a thumbnail variation at the requested resolution (`1280x720` default, or `1920x1080`, `1080x1920`, etc.)
    /// in high-quality JPG or PNG, runs full 9-point QC, records export asset, and never modifies source video.
    pub fn export_variation(
        &self,
        opts: ExportOptions,
        default_output_dir: &Path,
    ) -> ThumbnailResult<ExportResult> {
        let mut conn = self.db()?;
        let (project_id, cfg_str, video_id, proj_title): (String, String, String, String) = conn
            .query_row(
                "SELECT v.project_id, v.design_config, p.video_id, p.title
                 FROM thumbnail_variations v
                 JOIN thumbnail_projects p ON p.id = v.project_id
                 WHERE v.id = ?1",
                params![opts.variation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| ThumbnailError::NotFound("Variasi untuk ekspor tidak ditemukan".into()))?;

        let config: DesignConfig = serde_json::from_str(&cfg_str)?;
        let clip_ctx = load_clip_context(&conn, &video_id).ok();

        let w = opts.width.clamp(320, 4096);
        let h = opts.height.clamp(180, 4096);
        let fmt = if opts.format.trim().eq_ignore_ascii_case("png") {
            "png"
        } else {
            "jpg"
        };

        let rendered = render_thumbnail(&config, w, h, &self.fonts, clip_ctx.as_ref())?;

        let out_path = if let Some(ref custom_dst) = opts.destination_path.filter(|s| !s.trim().is_empty()) {
            let p = PathBuf::from(custom_dst);
            if p.is_dir() {
                let slug = sanitize_filename(&proj_title);
                p.join(format!("AryoClip_Thumb_{slug}_{w}x{h}.{fmt}"))
            } else {
                p
            }
        } else {
            let exports_dir = default_output_dir.join("Thumbnails");
            fs::create_dir_all(&exports_dir)?;
            let slug = sanitize_filename(&proj_title);
            exports_dir.join(format!(
                "AryoClip_Thumb_{slug}_{w}x{h}_{}.{fmt}",
                &opts.variation_id[..opts.variation_id.len().min(8)]
            ))
        };

        // Guard: NEVER overwrite source video file!
        if let Some(ref ctx) = clip_ctx {
            if !ctx.video_path.is_empty() && Path::new(&ctx.video_path) == out_path.as_path() {
                return Err(ThumbnailError::Validation(
                    "Path ekspor tidak boleh menimpa file video sumber!".into(),
                ));
            }
        }

        let size_bytes = save_rendered_image(&rendered.image, &out_path, fmt, opts.quality)?;
        let now = utc_now_iso();

        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE thumbnail_projects SET status = 'exported', updated_at = ?1 WHERE id = ?2",
            params![now, project_id],
        )?;
        let export_meta = serde_json::json!({
            "width": w,
            "height": h,
            "format": fmt,
            "size_bytes": size_bytes,
            "quality_score": rendered.quality_report.overall_score
        });
        tx.execute(
            "INSERT INTO thumbnail_assets (id, project_id, asset_type, asset_path, metadata, created_at)
             VALUES (?1, ?2, 'export', ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                project_id,
                out_path.to_string_lossy().to_string(),
                export_meta.to_string(),
                now
            ],
        )?;

        let mut attached = false;
        if opts.attach_to_clip {
            let rows = tx.execute(
                "UPDATE clips SET thumb_path = ?1, updated_at = ?2 WHERE id = ?3",
                params![out_path.to_string_lossy().to_string(), now, video_id],
            )?;
            attached = rows > 0;
        }
        tx.commit()?;

        let _ = score_image_frame; // keep helper linked cleanly

        Ok(ExportResult {
            output_path: out_path.to_string_lossy().to_string(),
            width: w,
            height: h,
            format: fmt.to_string(),
            size_bytes,
            attached_to_clip: attached,
            quality_report: rendered.quality_report,
        })
    }
}

fn read_file_as_data_url(path: &str) -> Option<String> {
    let p = Path::new(path);
    if !p.is_file() {
        return None;
    }
    let bytes = fs::read(p).ok()?;
    let mime = match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

fn read_file_thumbnail_data_url(path: &str, max_w: u32) -> Option<String> {
    let p = Path::new(path);
    if !p.is_file() {
        return None;
    }
    let img = image::open(p).ok()?;
    encode_preview_jpeg_data_url(&img, max_w)
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() {
                '_'
            } else {
                '_'
            }
        })
        .take(36)
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "Thumbnail".into()
    } else {
        trimmed.to_string()
    }
}
