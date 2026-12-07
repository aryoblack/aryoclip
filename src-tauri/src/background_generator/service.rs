use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::background_generator::asset_manager::AssetManager;
use crate::background_generator::loop_engine::LoopEngine;
use crate::background_generator::migrations::{open_db, run_migrations};
use crate::background_generator::models::{
    BackgroundAsset, BackgroundGenerationJob, BackgroundProject, BackgroundProjectBundle,
    BgAspectRatio, GenerateBackgroundRequest, GenerationMode, MotionEffect, StockSearchResult,
};
use crate::background_generator::motion_engine::MotionEngine;
use crate::background_generator::prompt_engine::PromptEngine;
use crate::background_generator::providers::ai_image_provider::OpenAiCompatImageProvider;
use crate::background_generator::providers::ai_video_provider::CompatAiVideoProvider;
use crate::background_generator::providers::stock_provider::{
    download_stock_video, PexelsStockProvider, PixabayStockProvider,
};
use crate::background_generator::providers::traits::{AiImageProvider, AiVideoProvider, StockVideoProvider};
use crate::background_generator::repository::BgRepository;
use crate::background_generator::scene_generator::SceneGenerator;
use crate::background_generator::{resolve_db_path, utc_now_iso, validate_media_file, ALLOWED_IMAGE_EXTS, BgError, BgResult};
use crate::quote::visual_service::VisualAssetService;
use crate::thumbnail::ai_provider::load_active_provider_config;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgProgressState {
    pub job_id: String,
    pub background_project_id: String,
    pub status: String,
    pub percent: f32,
    pub stage: String,
    pub detail: String,
    pub error: Option<String>,
}

pub struct BackgroundGeneratorService {
    pub db_path: PathBuf,
    pub data_dir: PathBuf,
    pub engine_dir: PathBuf,
    pub progress: RwLock<BgProgressState>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl BackgroundGeneratorService {
    pub fn new(data_dir: PathBuf, engine_dir: PathBuf) -> BgResult<Self> {
        let db_path = resolve_db_path(&data_dir);
        let conn = open_db(&db_path)?;
        run_migrations(&conn)?;
        Ok(Self {
            db_path,
            data_dir,
            engine_dir,
            progress: RwLock::new(BgProgressState {
                job_id: String::new(),
                background_project_id: String::new(),
                status: "idle".into(),
                percent: 0.0,
                stage: "idle".into(),
                detail: String::new(),
                error: None,
            }),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn db(&self) -> BgResult<Connection> {
        open_db(&self.db_path)
    }

    fn set_progress(&self, job_id: &str, proj_id: &str, status: &str, pct: f32, stage: &str, detail: impl Into<String>, err: Option<String>) {
        if let Ok(mut p) = self.progress.write() {
            p.job_id = job_id.into();
            p.background_project_id = proj_id.into();
            p.status = status.into();
            p.percent = pct;
            p.stage = stage.into();
            p.detail = detail.into();
            p.error = err;
        }
    }

    pub fn get_progress(&self) -> BgProgressState {
        self.progress.read().map(|g| g.clone()).unwrap_or(BgProgressState {
            job_id: String::new(),
            background_project_id: String::new(),
            status: "idle".into(),
            percent: 0.0,
            stage: "idle".into(),
            detail: String::new(),
            error: None,
        })
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        if let Ok(mut p) = self.progress.write() {
            if p.status == "running" {
                p.status = "cancelled".into();
                p.stage = "cancelled".into();
                p.detail = "Membatalkan pembuatan background…".into();
            }
        }
    }

    fn check_cancel(&self) -> BgResult<()> {
        if self.cancel_flag.load(Ordering::Relaxed) {
            return Err(BgError::Cancelled);
        }
        Ok(())
    }

    pub async fn search_stock(
        &self,
        query: &str,
        provider: Option<&str>,
        aspect_ratio: &str,
        min_duration_s: u32,
    ) -> BgResult<Vec<StockSearchResult>> {
        let orientation = match aspect_ratio {
            "16:9" => "landscape",
            "1:1" => "square",
            _ => "portrait",
        };
        let prov = provider.unwrap_or("all").to_ascii_lowercase();
        let mut all = Vec::new();
        let mut last_err = None;

        if prov == "all" || prov == "pexels" {
            let pex = PexelsStockProvider::new(None);
            match pex.search(query, orientation, min_duration_s, 10).await {
                Ok(mut r) => all.append(&mut r),
                Err(e) => last_err = Some(e),
            }
        }
        if prov == "all" || prov == "pixabay" {
            let pix = PixabayStockProvider::new(None);
            match pix.search(query, orientation, min_duration_s, 10).await {
                Ok(mut r) => all.append(&mut r),
                Err(e) => {
                    if last_err.is_none() {
                        last_err = Some(e);
                    }
                }
            }
        }
        if all.is_empty() {
            if let Some(e) = last_err {
                return Err(e);
            }
        }
        Ok(all)
    }

    pub async fn download_stock_asset(
        &self,
        item: StockSearchResult,
        bg_project_id: Option<&str>,
    ) -> BgResult<BackgroundAsset> {
        let dir = AssetManager::bg_assets_dir(&self.data_dir).join("stock");
        let id = format!("bga_{}", Uuid::new_v4().simple());
        let mp4_path = dir.join(format!("{id}.mp4"));
        download_stock_video(&item.video_url, &mp4_path).await?;

        let thumb_path = dir.join(format!("{id}.jpg"));
        let thumb_ok = AssetManager::extract_thumbnail(&self.engine_dir, &mp4_path, &thumb_path);
        let (dur, w, h) = LoopEngine::probe_duration_and_dims(&self.engine_dir, &mp4_path);

        let asset = BackgroundAsset {
            id,
            background_project_id: bg_project_id.map(String::from),
            scene_id: None,
            asset_type: "video".into(),
            provider: item.provider,
            original_url: item.video_url,
            local_path: mp4_path.to_string_lossy().to_string(),
            thumbnail_path: if thumb_ok { thumb_path.to_string_lossy().to_string() } else { String::new() },
            duration: if dur > 0.0 { dur } else { item.duration_s },
            width: if w > 0 { w } else { item.width },
            height: if h > 0 { h } else { item.height },
            license_metadata: item.license,
            attribution: item.attribution,
            created_at: utc_now_iso(),
        };
        let conn = self.db()?;
        BgRepository::insert_asset(&conn, &asset)?;
        Ok(asset)
    }

    pub async fn generate_background(&self, req: GenerateBackgroundRequest) -> BgResult<BackgroundProjectBundle> {
        self.cancel_flag.store(false, Ordering::Relaxed);
        let proj_id = format!("bgp_{}", Uuid::new_v4().simple());
        let job_id = format!("bgj_{}", Uuid::new_v4().simple());
        let now = utc_now_iso();

        let title = req
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                let snippet: String = req.quote_text.chars().take(36).collect();
                if snippet.trim().is_empty() {
                    format!("Background {}", req.style)
                } else {
                    snippet
                }
            });

        let proj = BackgroundProject {
            id: proj_id.clone(),
            project_id: req.quote_project_id.clone(),
            title,
            quote_text: req.quote_text.clone(),
            theme: req.theme.clone(),
            mood: req.mood.clone(),
            style: req.style.clone(),
            generation_mode: req.generation_mode.as_str().into(),
            aspect_ratio: req.aspect_ratio.clone(),
            duration: req.duration.clamp(5, 180),
            resolution: req.resolution.clone(),
            fps: req.fps.clamp(24, 60),
            status: "running".into(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        let job = BackgroundGenerationJob {
            id: job_id.clone(),
            background_project_id: proj_id.clone(),
            provider: req.generation_mode.as_str().into(),
            provider_job_id: String::new(),
            generation_type: req.generation_mode.as_str().into(),
            prompt: req.custom_prompt.clone().unwrap_or_else(|| req.quote_text.clone()),
            status: "running".into(),
            progress: 5.0,
            error_message: None,
            retry_count: 0,
            started_at: Some(now.clone()),
            completed_at: None,
            created_at: now.clone(),
        };

        {
            let conn = self.db()?;
            BgRepository::insert_project(&conn, &proj)?;
            BgRepository::insert_job(&conn, &job)?;
        }

        match self.execute_generation(&proj_id, &job_id, &req).await {
            Ok((idea, prompt_bundle)) => {
                let conn = self.db()?;
                BgRepository::update_project_status(&conn, &proj_id, "done")?;
                BgRepository::update_job(&conn, &job_id, "done", 100.0, None, None, true)?;
                self.set_progress(&job_id, &proj_id, "done", 100.0, "completed", "Background video selesai dibuat.", None);
                let mut bundle = BgRepository::get_project_bundle(&conn, &proj_id)?;
                bundle.idea = Some(idea);
                bundle.prompt_bundle = Some(prompt_bundle);
                Ok(bundle)
            }
            Err(err) => {
                let is_cancel = matches!(err, BgError::Cancelled);
                let st = if is_cancel { "cancelled" } else { "failed" };
                let msg = err.to_string();
                if let Ok(conn) = self.db() {
                    let _ = BgRepository::update_project_status(&conn, &proj_id, st);
                    let _ = BgRepository::update_job(&conn, &job_id, st, 0.0, None, Some(&msg), true);
                }
                self.set_progress(&job_id, &proj_id, st, 0.0, st, &msg, Some(msg.clone()));
                Err(err)
            }
        }
    }

    async fn execute_generation(
        &self,
        proj_id: &str,
        job_id: &str,
        req: &GenerateBackgroundRequest,
    ) -> BgResult<(crate::background_generator::models::BackgroundIdea, crate::background_generator::models::PromptBundle)> {
        self.set_progress(job_id, proj_id, "running", 12.0, "analyzing", "AI menganalisis quote & menyusun prompt sinematik…", None);
        self.check_cancel()?;

        let ai_cfg = {
            let conn = self.db()?;
            load_active_provider_config(&conn)
        };
        let (idea, prompt_bundle) = PromptEngine::analyze_and_build(ai_cfg, req).await;
        let scenes = SceneGenerator::generate_scenes(proj_id, req, &idea, &prompt_bundle);
        {
            let conn = self.db()?;
            for sc in &scenes {
                BgRepository::insert_scene(&conn, sc)?;
            }
        }

        let work_dir = AssetManager::bg_assets_dir(&self.data_dir).join("work").join(proj_id);
        fs::create_dir_all(&work_dir)?;
        let out_dir = AssetManager::bg_assets_dir(&self.data_dir).join("renders");
        fs::create_dir_all(&out_dir)?;

        let ratio = BgAspectRatio::from_str_lossy(&req.aspect_ratio);
        let total_dur = req.duration.clamp(5, 180) as f64;
        let fps = req.fps.clamp(24, 60);

        self.set_progress(job_id, proj_id, "running", 35.0, "acquiring_visuals", "Menyiapkan footage / visual per scene…", None);
        self.check_cancel()?;

        // Resolve optional AI video provider from DB settings
        let ai_vid_provider = {
            let conn = self.db()?;
            let providers = BgRepository::list_providers(&conn).unwrap_or_default();
            providers
                .into_iter()
                .find(|p| p.provider_type == "ai_video" && p.enabled)
                .map(|p| {
                    let base = p.configuration["base_url"].as_str().unwrap_or("").to_string();
                    let model = p.configuration["model"].as_str().unwrap_or("gen3a_turbo").to_string();
                    let max_d = p.configuration["max_duration_s"].as_u64().unwrap_or(10) as u32;
                    CompatAiVideoProvider::new(p.provider_name, base, model, max_d)
                })
                .filter(|p| p.is_configured())
        };

        let mut scene_clips: Vec<PathBuf> = Vec::new();
        let mut used_provider = "hybrid_motion".to_string();
        let mut license_note = "Generated locally by AryoClip Motion Engine".to_string();
        let mut attribution = String::new();
        let mut orig_url = String::new();

        // Explicit user-supplied image for Image-to-Video
        let user_img_path = req
            .source_image_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|p| validate_media_file(p, ALLOWED_IMAGE_EXTS))
            .transpose()?;

        // Explicit selected stock video URL
        if let Some(ref s_url) = req.stock_video_url.as_deref().filter(|s| !s.trim().is_empty()) {
            let dl_path = work_dir.join("selected_stock.mp4");
            download_stock_video(s_url, &dl_path).await?;
            let enh_path = work_dir.join("enhanced_stock.mp4");
            MotionEngine::enhance_video(
                &self.engine_dir,
                &dl_path,
                &enh_path,
                ratio,
                &req.resolution,
                fps,
                total_dur,
                &req.enhancement,
            )?;
            scene_clips.push(enh_path);
            used_provider = req.stock_provider.clone().unwrap_or_else(|| "stock".into());
            license_note = "Stock footage (lihat atribusi sumber)".into();
            orig_url = s_url.to_string();
        } else {
            for (idx, sc) in scenes.iter().enumerate() {
                self.check_cancel()?;
                let pct = 35.0 + ((idx as f32 + 1.0) / scenes.len().max(1) as f32) * 40.0;
                self.set_progress(
                    job_id,
                    proj_id,
                    "running",
                    pct,
                    "processing_scene",
                    format!("Memproses Scene {}/{}…", idx + 1, scenes.len()),
                    None,
                );

                let sc_out = work_dir.join(format!("scene_{:02}.mp4", idx + 1));
                let mut produced = false;

                // 1) Text-to-Video mode (or Hybrid with configured AI Video provider)
                if req.generation_mode == GenerationMode::TextToVideo {
                    if let Some(ref vid_prov) = ai_vid_provider {
                        if let Ok(sub) = vid_prov
                            .submit_text_to_video(&sc.video_prompt, &prompt_bundle.negative_prompt, &req.aspect_ratio, sc.duration.round() as u32)
                            .await
                        {
                            if let Some(url) = Self::await_video_url(vid_prov, &sub, &self.cancel_flag).await? {
                                let raw_dl = work_dir.join(format!("t2v_raw_{idx}.mp4"));
                                download_stock_video(&url, &raw_dl).await?;
                                MotionEngine::enhance_video(&self.engine_dir, &raw_dl, &sc_out, ratio, &req.resolution, fps, sc.duration, &req.enhancement)?;
                                used_provider = vid_prov.name().to_string();
                                orig_url = url;
                                produced = true;
                            }
                        }
                    }
                }

                // 2) Stock Footage search in StockFootage or Hybrid mode
                if !produced && matches!(req.generation_mode, GenerationMode::StockFootage | GenerationMode::Hybrid) {
                    let kw = idea.footage_keywords.get(idx).or_else(|| idea.footage_keywords.first()).map(String::as_str).unwrap_or("cinematic nature");
                    if let Ok(found) = self.search_stock(kw, req.stock_provider.as_deref(), &req.aspect_ratio, 4).await {
                        if let Some(pick) = found.get(idx % found.len().max(1)).or_else(|| found.first()) {
                            let raw_dl = work_dir.join(format!("stock_raw_{idx}.mp4"));
                            if download_stock_video(&pick.video_url, &raw_dl).await.is_ok() {
                                MotionEngine::enhance_video(&self.engine_dir, &raw_dl, &sc_out, ratio, &req.resolution, fps, sc.duration, &req.enhancement)?;
                                used_provider = pick.provider.clone();
                                license_note = pick.license.clone();
                                attribution = pick.attribution.clone();
                                orig_url = pick.video_url.clone();
                                produced = true;
                            }
                        }
                    }
                }

                // 3) Image-to-Video or AI Image + Motion Engine fallback
                if !produced {
                    let img_path = if let Some(ref uimg) = user_img_path {
                        uimg.clone()
                    } else {
                        let ai_png = work_dir.join(format!("scene_img_{idx}.png"));
                        let img_prov = OpenAiCompatImageProvider::new();
                        if let Ok(Some(_)) = img_prov.generate_image(&sc.image_prompt, &req.aspect_ratio, &ai_png).await {
                            used_provider = "openai_image+motion".into();
                            ai_png
                        } else {
                            let proc_png = work_dir.join(format!("proc_plate_{idx}.png"));
                            AssetManager::generate_procedural_plate(&proc_png, ratio, &req.resolution, &idea)?;
                            proc_png
                        }
                    };

                    let mut i2v_done = false;
                    if matches!(req.generation_mode, GenerationMode::ImageToVideo | GenerationMode::Hybrid) {
                        if let Some(ref vid_prov) = ai_vid_provider {
                            if let Ok(sub) = vid_prov
                                .submit_image_to_video(&img_path, &sc.video_prompt, &req.aspect_ratio, sc.duration.round() as u32)
                                .await
                            {
                                if let Some(url) = Self::await_video_url(vid_prov, &sub, &self.cancel_flag).await? {
                                    let raw_dl = work_dir.join(format!("i2v_raw_{idx}.mp4"));
                                    download_stock_video(&url, &raw_dl).await?;
                                    MotionEngine::enhance_video(&self.engine_dir, &raw_dl, &sc_out, ratio, &req.resolution, fps, sc.duration, &req.enhancement)?;
                                    used_provider = format!("{}_i2v", vid_prov.name());
                                    orig_url = url;
                                    i2v_done = true;
                                }
                            }
                        }
                    }

                    if !i2v_done {
                        let motion = if idx == 0 {
                            req.motion_effect
                        } else {
                            MotionEffect::from_str_lossy(&sc.camera_movement)
                        };
                        MotionEngine::animate_still_image(
                            &self.engine_dir,
                            &img_path,
                            &sc_out,
                            ratio,
                            &req.resolution,
                            fps,
                            sc.duration,
                            motion,
                            &req.enhancement,
                        )?;
                    }
                }

                if let Ok(conn) = self.db() {
                    let _ = BgRepository::update_scene_asset(&conn, &sc.id, &sc_out.to_string_lossy(), "done");
                }
                scene_clips.push(sc_out);
            }
        }

        self.check_cancel()?;
        self.set_progress(job_id, proj_id, "running", 84.0, "loop_and_finalize", "Menggabungkan scene & membuat seamless auto-loop…", None);

        let final_id = format!("bga_{}", Uuid::new_v4().simple());
        let final_mp4 = out_dir.join(format!("{final_id}.mp4"));
        let clip_refs: Vec<&Path> = scene_clips.iter().map(|p| p.as_path()).collect();
        LoopEngine::concat_and_loop(
            &self.engine_dir,
            &clip_refs,
            &final_mp4,
            total_dur,
            req.enhancement.auto_loop,
        )?;

        let thumb_jpg = out_dir.join(format!("{final_id}.jpg"));
        let thumb_ok = AssetManager::extract_thumbnail(&self.engine_dir, &final_mp4, &thumb_jpg);
        let (dur, w, h) = LoopEngine::probe_duration_and_dims(&self.engine_dir, &final_mp4);

        let asset = BackgroundAsset {
            id: final_id,
            background_project_id: Some(proj_id.to_string()),
            scene_id: None,
            asset_type: "video".into(),
            provider: used_provider,
            original_url: orig_url,
            local_path: final_mp4.to_string_lossy().to_string(),
            thumbnail_path: if thumb_ok { thumb_jpg.to_string_lossy().to_string() } else { String::new() },
            duration: if dur > 0.0 { dur } else { total_dur },
            width: w,
            height: h,
            license_metadata: license_note,
            attribution,
            created_at: utc_now_iso(),
        };
        {
            let conn = self.db()?;
            BgRepository::insert_asset(&conn, &asset)?;
            if let Some(ref qpid) = req.quote_project_id.as_deref().filter(|s| !s.trim().is_empty()) {
                let _ = AssetManager::attach_to_quote_project(&conn, &asset, qpid);
            }
        }

        // Cleanup temporary scene work directory
        let _ = fs::remove_dir_all(&work_dir);
        Ok((idea, prompt_bundle))
    }

    async fn await_video_url(
        prov: &CompatAiVideoProvider,
        sub: &crate::background_generator::providers::traits::VideoJobSubmitResult,
        cancel_flag: &AtomicBool,
    ) -> BgResult<Option<String>> {
        if let Some(ref u) = sub.immediate_video_url {
            return Ok(Some(u.clone()));
        }
        if sub.provider_job_id.trim().is_empty() {
            return Ok(None);
        }
        for _ in 0..30 {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(BgError::Cancelled);
            }
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let res = prov.poll_job(&sub.provider_job_id).await?;
            if res.status == "done" {
                return Ok(res.video_url);
            }
            if res.status == "failed" {
                return Err(BgError::Provider(res.error.unwrap_or_else(|| "AI Video job gagal".into())));
            }
        }
        Err(BgError::Provider("Timeout menunggu hasil AI Video provider".into()))
    }

    pub fn save_provider_key(&self, provider_name: &str, api_key: &str) -> BgResult<()> {
        VisualAssetService::save_provider_key(provider_name, api_key).map_err(|e| BgError::Security(e.to_string()))
    }

    pub fn attach_asset_to_quote(&self, asset_id: &str, quote_project_id: &str) -> BgResult<String> {
        let conn = self.db()?;
        let asset = BgRepository::get_asset(&conn, asset_id)?;
        AssetManager::attach_to_quote_project(&conn, &asset, quote_project_id)
    }
}
