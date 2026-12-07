use rusqlite::{params, Connection};
use serde_json::Value;
use uuid::Uuid;

use crate::background_generator::models::{
    BackgroundAsset, BackgroundGenerationJob, BackgroundPreset, BackgroundProject,
    BackgroundProjectBundle, BackgroundProviderSetting, BackgroundScene,
};
use crate::background_generator::{utc_now_iso, BgError, BgResult};

pub struct BgRepository;

impl BgRepository {
    pub fn insert_project(conn: &Connection, p: &BackgroundProject) -> BgResult<()> {
        conn.execute(
            "INSERT INTO background_projects
             (id, project_id, title, quote_text, theme, mood, style, generation_mode,
              aspect_ratio, duration, resolution, fps, status, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                p.id,
                p.project_id,
                p.title,
                p.quote_text,
                p.theme,
                p.mood,
                p.style,
                p.generation_mode,
                p.aspect_ratio,
                p.duration as i64,
                p.resolution,
                p.fps as i64,
                p.status,
                p.created_at,
                p.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_project_status(conn: &Connection, id: &str, status: &str) -> BgResult<()> {
        conn.execute(
            "UPDATE background_projects SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status, utc_now_iso(), id],
        )?;
        Ok(())
    }

    pub fn get_project(conn: &Connection, id: &str) -> BgResult<BackgroundProject> {
        conn.query_row(
            "SELECT id, project_id, title, quote_text, theme, mood, style, generation_mode,
                    aspect_ratio, duration, resolution, fps, status, created_at, updated_at
             FROM background_projects WHERE id = ?1",
            params![id],
            |r| {
                Ok(BackgroundProject {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    title: r.get(2)?,
                    quote_text: r.get(3)?,
                    theme: r.get(4)?,
                    mood: r.get(5)?,
                    style: r.get(6)?,
                    generation_mode: r.get(7)?,
                    aspect_ratio: r.get(8)?,
                    duration: r.get::<_, i64>(9)?.max(1) as u32,
                    resolution: r.get(10)?,
                    fps: r.get::<_, i64>(11)?.max(24) as u32,
                    status: r.get(12)?,
                    created_at: r.get(13)?,
                    updated_at: r.get(14)?,
                })
            },
        )
        .map_err(|_| BgError::NotFound(format!("Background project '{id}' tidak ditemukan")))
    }

    pub fn list_projects(conn: &Connection, limit: usize) -> BgResult<Vec<BackgroundProject>> {
        let mut stmt = conn.prepare(
            "SELECT id, project_id, title, quote_text, theme, mood, style, generation_mode,
                    aspect_ratio, duration, resolution, fps, status, created_at, updated_at
             FROM background_projects ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(BackgroundProject {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    title: r.get(2)?,
                    quote_text: r.get(3)?,
                    theme: r.get(4)?,
                    mood: r.get(5)?,
                    style: r.get(6)?,
                    generation_mode: r.get(7)?,
                    aspect_ratio: r.get(8)?,
                    duration: r.get::<_, i64>(9)?.max(1) as u32,
                    resolution: r.get(10)?,
                    fps: r.get::<_, i64>(11)?.max(24) as u32,
                    status: r.get(12)?,
                    created_at: r.get(13)?,
                    updated_at: r.get(14)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn insert_scene(conn: &Connection, s: &BackgroundScene) -> BgResult<()> {
        conn.execute(
            "INSERT INTO background_scenes
             (id, background_project_id, scene_number, scene_description, image_prompt, video_prompt,
              camera_movement, duration, transition, asset_path, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                s.id,
                s.background_project_id,
                s.scene_number,
                s.scene_description,
                s.image_prompt,
                s.video_prompt,
                s.camera_movement,
                s.duration,
                s.transition,
                s.asset_path,
                s.status,
                s.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_scene_asset(conn: &Connection, scene_id: &str, asset_path: &str, status: &str) -> BgResult<()> {
        conn.execute(
            "UPDATE background_scenes SET asset_path = ?1, status = ?2 WHERE id = ?3",
            params![asset_path, status, scene_id],
        )?;
        Ok(())
    }

    pub fn list_scenes(conn: &Connection, bg_project_id: &str) -> BgResult<Vec<BackgroundScene>> {
        let mut stmt = conn.prepare(
            "SELECT id, background_project_id, scene_number, scene_description, image_prompt, video_prompt,
                    camera_movement, duration, transition, asset_path, status, created_at
             FROM background_scenes WHERE background_project_id = ?1 ORDER BY scene_number ASC",
        )?;
        let rows = stmt
            .query_map(params![bg_project_id], |r| {
                Ok(BackgroundScene {
                    id: r.get(0)?,
                    background_project_id: r.get(1)?,
                    scene_number: r.get(2)?,
                    scene_description: r.get(3)?,
                    image_prompt: r.get(4)?,
                    video_prompt: r.get(5)?,
                    camera_movement: r.get(6)?,
                    duration: r.get(7)?,
                    transition: r.get(8)?,
                    asset_path: r.get(9)?,
                    status: r.get(10)?,
                    created_at: r.get(11)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn insert_asset(conn: &Connection, a: &BackgroundAsset) -> BgResult<()> {
        conn.execute(
            "INSERT INTO background_assets
             (id, background_project_id, scene_id, asset_type, provider, original_url,
              local_path, thumbnail_path, duration, width, height, license_metadata, attribution, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![
                a.id,
                a.background_project_id,
                a.scene_id,
                a.asset_type,
                a.provider,
                a.original_url,
                a.local_path,
                a.thumbnail_path,
                a.duration,
                a.width as i64,
                a.height as i64,
                a.license_metadata,
                a.attribution,
                a.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_assets(conn: &Connection, bg_project_id: Option<&str>, limit: usize) -> BgResult<Vec<BackgroundAsset>> {
        let sql = if bg_project_id.is_some() {
            "SELECT id, background_project_id, scene_id, asset_type, provider, original_url,
                    local_path, thumbnail_path, duration, width, height, license_metadata, attribution, created_at
             FROM background_assets WHERE background_project_id = ?1 ORDER BY created_at DESC LIMIT ?2"
        } else {
            "SELECT id, background_project_id, scene_id, asset_type, provider, original_url,
                    local_path, thumbnail_path, duration, width, height, license_metadata, attribution, created_at
             FROM background_assets ORDER BY created_at DESC LIMIT ?1"
        };
        let mut stmt = conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<BackgroundAsset> {
            Ok(BackgroundAsset {
                id: r.get(0)?,
                background_project_id: r.get(1)?,
                scene_id: r.get(2)?,
                asset_type: r.get(3)?,
                provider: r.get(4)?,
                original_url: r.get(5)?,
                local_path: r.get(6)?,
                thumbnail_path: r.get(7)?,
                duration: r.get(8)?,
                width: r.get::<_, i64>(9)?.max(0) as u32,
                height: r.get::<_, i64>(10)?.max(0) as u32,
                license_metadata: r.get(11)?,
                attribution: r.get(12)?,
                created_at: r.get(13)?,
            })
        };
        let rows = if let Some(pid) = bg_project_id {
            stmt.query_map(params![pid, limit as i64], map_row)?
                .filter_map(Result::ok)
                .collect()
        } else {
            stmt.query_map(params![limit as i64], map_row)?
                .filter_map(Result::ok)
                .collect()
        };
        Ok(rows)
    }

    pub fn get_asset(conn: &Connection, id: &str) -> BgResult<BackgroundAsset> {
        conn.query_row(
            "SELECT id, background_project_id, scene_id, asset_type, provider, original_url,
                    local_path, thumbnail_path, duration, width, height, license_metadata, attribution, created_at
             FROM background_assets WHERE id = ?1",
            params![id],
            |r| {
                Ok(BackgroundAsset {
                    id: r.get(0)?,
                    background_project_id: r.get(1)?,
                    scene_id: r.get(2)?,
                    asset_type: r.get(3)?,
                    provider: r.get(4)?,
                    original_url: r.get(5)?,
                    local_path: r.get(6)?,
                    thumbnail_path: r.get(7)?,
                    duration: r.get(8)?,
                    width: r.get::<_, i64>(9)?.max(0) as u32,
                    height: r.get::<_, i64>(10)?.max(0) as u32,
                    license_metadata: r.get(11)?,
                    attribution: r.get(12)?,
                    created_at: r.get(13)?,
                })
            },
        )
        .map_err(|_| BgError::NotFound(format!("Background asset '{id}' tidak ditemukan")))
    }

    pub fn delete_asset_if_unused(conn: &Connection, id: &str) -> BgResult<()> {
        let asset = Self::get_asset(conn, id)?;
        let used_in_quote: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM quote_assets WHERE file_path = ?1 AND deleted_at IS NULL",
                params![asset.local_path],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if used_in_quote > 0 {
            return Err(BgError::Validation(
                "Asset sedang digunakan pada project AI Quote Video dan tidak dapat dihapus".into(),
            ));
        }
        conn.execute("DELETE FROM background_assets WHERE id = ?1", params![id])?;
        let p = std::path::Path::new(&asset.local_path);
        if p.is_file() {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    pub fn insert_job(conn: &Connection, j: &BackgroundGenerationJob) -> BgResult<()> {
        conn.execute(
            "INSERT INTO background_generation_jobs
             (id, background_project_id, provider, provider_job_id, generation_type, prompt,
              status, progress, error_message, retry_count, started_at, completed_at, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                j.id,
                j.background_project_id,
                j.provider,
                j.provider_job_id,
                j.generation_type,
                j.prompt,
                j.status,
                j.progress,
                j.error_message,
                j.retry_count,
                j.started_at,
                j.completed_at,
                j.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_job(
        conn: &Connection,
        job_id: &str,
        status: &str,
        progress: f32,
        provider_job_id: Option<&str>,
        error_message: Option<&str>,
        completed: bool,
    ) -> BgResult<()> {
        let now = utc_now_iso();
        conn.execute(
            "UPDATE background_generation_jobs
             SET status = ?1,
                 progress = ?2,
                 provider_job_id = COALESCE(?3, provider_job_id),
                 error_message = ?4,
                 completed_at = CASE WHEN ?5 = 1 THEN ?6 ELSE completed_at END
             WHERE id = ?7",
            params![
                status,
                progress,
                provider_job_id,
                error_message,
                if completed { 1 } else { 0 },
                now,
                job_id,
            ],
        )?;
        Ok(())
    }

    pub fn increment_job_retry(conn: &Connection, job_id: &str) -> BgResult<()> {
        conn.execute(
            "UPDATE background_generation_jobs
             SET retry_count = retry_count + 1, status = 'queued', progress = 0.0, error_message = NULL
             WHERE id = ?1",
            params![job_id],
        )?;
        Ok(())
    }

    pub fn list_jobs(conn: &Connection, bg_project_id: Option<&str>, limit: usize) -> BgResult<Vec<BackgroundGenerationJob>> {
        let sql = if bg_project_id.is_some() {
            "SELECT id, background_project_id, provider, provider_job_id, generation_type, prompt,
                    status, progress, error_message, retry_count, started_at, completed_at, created_at
             FROM background_generation_jobs WHERE background_project_id = ?1 ORDER BY created_at DESC LIMIT ?2"
        } else {
            "SELECT id, background_project_id, provider, provider_job_id, generation_type, prompt,
                    status, progress, error_message, retry_count, started_at, completed_at, created_at
             FROM background_generation_jobs ORDER BY created_at DESC LIMIT ?1"
        };
        let mut stmt = conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<BackgroundGenerationJob> {
            Ok(BackgroundGenerationJob {
                id: r.get(0)?,
                background_project_id: r.get(1)?,
                provider: r.get(2)?,
                provider_job_id: r.get(3)?,
                generation_type: r.get(4)?,
                prompt: r.get(5)?,
                status: r.get(6)?,
                progress: r.get(7)?,
                error_message: r.get(8)?,
                retry_count: r.get(9)?,
                started_at: r.get(10)?,
                completed_at: r.get(11)?,
                created_at: r.get(12)?,
            })
        };
        let rows = if let Some(pid) = bg_project_id {
            stmt.query_map(params![pid, limit as i64], map_row)?
                .filter_map(Result::ok)
                .collect()
        } else {
            stmt.query_map(params![limit as i64], map_row)?
                .filter_map(Result::ok)
                .collect()
        };
        Ok(rows)
    }

    pub fn list_presets(conn: &Connection) -> BgResult<Vec<BackgroundPreset>> {
        let mut stmt = conn.prepare(
            "SELECT id, name, category, prompt_template, settings, is_default, created_at
             FROM background_presets ORDER BY is_default DESC, name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_s: String = r.get(4)?;
                let settings: Value = serde_json::from_str(&raw_s).unwrap_or_else(|_| Value::Object(Default::default()));
                Ok(BackgroundPreset {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    category: r.get(2)?,
                    prompt_template: r.get(3)?,
                    settings,
                    is_default: r.get::<_, i64>(5)? != 0,
                    created_at: r.get(6)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn create_preset(
        conn: &Connection,
        name: &str,
        category: &str,
        prompt_template: &str,
        settings: Value,
    ) -> BgResult<BackgroundPreset> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(BgError::Validation("Nama preset wajib diisi".into()));
        }
        let id = format!("bgpre_{}", Uuid::new_v4().simple());
        let now = utc_now_iso();
        conn.execute(
            "INSERT INTO background_presets (id, name, category, prompt_template, settings, is_default, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![id, clean_name, category.trim(), prompt_template.trim(), settings.to_string(), now],
        )?;
        Ok(BackgroundPreset {
            id,
            name: clean_name.to_string(),
            category: category.trim().to_string(),
            prompt_template: prompt_template.trim().to_string(),
            settings,
            is_default: false,
            created_at: now,
        })
    }

    pub fn list_providers(conn: &Connection) -> BgResult<Vec<BackgroundProviderSetting>> {
        let mut stmt = conn.prepare(
            "SELECT id, provider_name, provider_type, enabled, configuration, created_at, updated_at
             FROM background_provider_settings ORDER BY provider_type ASC, provider_name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_c: String = r.get(4)?;
                let configuration: Value = serde_json::from_str(&raw_c).unwrap_or_else(|_| Value::Object(Default::default()));
                Ok(BackgroundProviderSetting {
                    id: r.get(0)?,
                    provider_name: r.get(1)?,
                    provider_type: r.get(2)?,
                    enabled: r.get::<_, i64>(3)? != 0,
                    configuration,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn update_provider(conn: &Connection, provider_name: &str, enabled: bool, configuration: Value) -> BgResult<()> {
        let now = utc_now_iso();
        conn.execute(
            "UPDATE background_provider_settings SET enabled = ?1, configuration = ?2, updated_at = ?3
             WHERE provider_name = ?4",
            params![if enabled { 1 } else { 0 }, configuration.to_string(), now, provider_name],
        )?;
        Ok(())
    }

    pub fn get_project_bundle(conn: &Connection, id: &str) -> BgResult<BackgroundProjectBundle> {
        let project = Self::get_project(conn, id)?;
        let scenes = Self::list_scenes(conn, id)?;
        let assets = Self::list_assets(conn, Some(id), 50)?;
        let jobs = Self::list_jobs(conn, Some(id), 20)?;
        Ok(BackgroundProjectBundle {
            project,
            scenes,
            assets,
            jobs,
            idea: None,
            prompt_bundle: None,
        })
    }
}
