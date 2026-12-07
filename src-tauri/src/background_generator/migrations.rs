use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};
use serde_json::json;

use crate::background_generator::{utc_now_iso, BgResult};

pub fn open_db(db_path: &Path) -> BgResult<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 30000;",
    )?;
    Ok(conn)
}

pub fn run_migrations(conn: &Connection) -> BgResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS background_schema_migrations (
           version    INTEGER PRIMARY KEY,
           name       TEXT NOT NULL,
           applied_at TEXT NOT NULL
         );",
    )?;

    let applied: HashSet<i64> = {
        let mut stmt = conn.prepare("SELECT version FROM background_schema_migrations")?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .filter_map(Result::ok)
            .collect();
        rows
    };

    if !applied.contains(&1) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(MIGRATION_001_SQL)?;
        tx.execute(
            "INSERT INTO background_schema_migrations (version, name, applied_at) VALUES (1, '001_background_generator_core', ?1)",
            params![utc_now_iso()],
        )?;
        tx.commit()?;
    }

    seed_default_presets(conn)?;
    seed_default_providers(conn)?;
    Ok(())
}

const MIGRATION_001_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS background_projects (
  id              TEXT PRIMARY KEY,
  project_id      TEXT,
  title           TEXT NOT NULL,
  quote_text      TEXT NOT NULL DEFAULT '',
  theme           TEXT NOT NULL DEFAULT 'Motivation',
  mood            TEXT NOT NULL DEFAULT 'Inspirational',
  style           TEXT NOT NULL DEFAULT 'Motivational',
  generation_mode TEXT NOT NULL DEFAULT 'hybrid',
  aspect_ratio    TEXT NOT NULL DEFAULT '9:16',
  duration        INTEGER NOT NULL DEFAULT 15,
  resolution      TEXT NOT NULL DEFAULT '1080p',
  fps             INTEGER NOT NULL DEFAULT 30,
  status          TEXT NOT NULL DEFAULT 'draft',
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bg_projects_updated ON background_projects (updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_bg_projects_quote_proj ON background_projects (project_id);

CREATE TABLE IF NOT EXISTS background_scenes (
  id                    TEXT PRIMARY KEY,
  background_project_id TEXT NOT NULL REFERENCES background_projects(id) ON DELETE CASCADE,
  scene_number          INTEGER NOT NULL,
  scene_description     TEXT NOT NULL DEFAULT '',
  image_prompt          TEXT NOT NULL DEFAULT '',
  video_prompt          TEXT NOT NULL DEFAULT '',
  camera_movement       TEXT NOT NULL DEFAULT 'slow_zoom_in',
  duration              REAL NOT NULL DEFAULT 5.0,
  transition            TEXT NOT NULL DEFAULT 'crossfade',
  asset_path            TEXT NOT NULL DEFAULT '',
  status                TEXT NOT NULL DEFAULT 'pending',
  created_at            TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bg_scenes_project ON background_scenes (background_project_id, scene_number);

CREATE TABLE IF NOT EXISTS background_assets (
  id                    TEXT PRIMARY KEY,
  background_project_id TEXT REFERENCES background_projects(id) ON DELETE SET NULL,
  scene_id              TEXT REFERENCES background_scenes(id) ON DELETE SET NULL,
  asset_type            TEXT NOT NULL CHECK (asset_type IN ('image', 'video')),
  provider              TEXT NOT NULL DEFAULT 'local',
  original_url          TEXT NOT NULL DEFAULT '',
  local_path            TEXT NOT NULL,
  thumbnail_path        TEXT NOT NULL DEFAULT '',
  duration              REAL NOT NULL DEFAULT 0.0,
  width                 INTEGER NOT NULL DEFAULT 0,
  height                INTEGER NOT NULL DEFAULT 0,
  license_metadata      TEXT NOT NULL DEFAULT '',
  attribution           TEXT NOT NULL DEFAULT '',
  created_at            TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bg_assets_project ON background_assets (background_project_id, created_at DESC);

CREATE TABLE IF NOT EXISTS background_generation_jobs (
  id                    TEXT PRIMARY KEY,
  background_project_id TEXT NOT NULL REFERENCES background_projects(id) ON DELETE CASCADE,
  provider              TEXT NOT NULL DEFAULT 'hybrid',
  provider_job_id       TEXT NOT NULL DEFAULT '',
  generation_type       TEXT NOT NULL DEFAULT 'hybrid',
  prompt                TEXT NOT NULL DEFAULT '',
  status                TEXT NOT NULL DEFAULT 'queued',
  progress              REAL NOT NULL DEFAULT 0.0,
  error_message         TEXT,
  retry_count           INTEGER NOT NULL DEFAULT 0,
  started_at            TEXT,
  completed_at          TEXT,
  created_at            TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bg_jobs_project ON background_generation_jobs (background_project_id, created_at DESC);

CREATE TABLE IF NOT EXISTS background_provider_settings (
  id            TEXT PRIMARY KEY,
  provider_name TEXT NOT NULL UNIQUE,
  provider_type TEXT NOT NULL CHECK (provider_type IN ('stock', 'ai_image', 'ai_video')),
  enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  configuration TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(configuration)),
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS background_presets (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL UNIQUE,
  category        TEXT NOT NULL,
  prompt_template TEXT NOT NULL,
  settings        TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(settings)),
  is_default      INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
  created_at      TEXT NOT NULL
);
"#;

fn seed_default_presets(conn: &Connection) -> BgResult<()> {
    let presets = [
        ("bgpre_cinematic_nature", "Cinematic Nature", "Nature", "misty mountain peaks at golden sunrise, drifting clouds, epic aerial cinema", "slow_zoom_in", 0.22),
        ("bgpre_dark_cinematic", "Dark Cinematic", "Moody", "dark atmospheric studio shadows, subtle volumetric light rays, dramatic contrast", "cinematic_push", 0.35),
        ("bgpre_motivational", "Motivational", "Motivation", "runner or climber silhouette facing glowing sunrise horizon, inspiring energy", "slow_zoom_in", 0.25),
        ("bgpre_luxury", "Luxury Lifestyle", "Success", "modern penthouse skyline view at twilight, warm gold reflections, refined elegance", "pan_right", 0.28),
        ("bgpre_emotional", "Emotional", "Emotion", "raindrops on quiet city window at night, soft bokeh streetlights, reflective mood", "slow_zoom_out", 0.32),
        ("bgpre_romantic", "Romantic", "Love", "warm golden hour ocean waves on quiet beach, soft pastel sky", "pan_left", 0.22),
        ("bgpre_islamic", "Islamic", "Spiritual", "serene mosque silhouette at dawn, peaceful lantern glow, calm desert sky", "tilt_up", 0.28),
        ("bgpre_minimalist", "Minimalist", "Clean", "clean architectural concrete shadows, soft natural daylight, calm negative space", "slow_zoom_in", 0.20),
        ("bgpre_urban_night", "Urban Night", "City", "rain-slicked neon city street at midnight, moody reflections, shallow depth of field", "cinematic_push", 0.32),
        ("bgpre_futuristic", "Futuristic", "Sci-Fi", "sleek neon cybernetic horizon, volumetric fog, cool teal and cyan glow", "ken_burns", 0.30),
        ("bgpre_abstract", "Abstract Motion", "Abstract", "flowing dark liquid silk waves, subtle iridescent light, seamless motion", "ken_burns", 0.24),
        ("bgpre_business", "Business Success", "Business", "glass skyscraper district at sunrise, crisp executive aesthetic", "tilt_up", 0.26),
        ("bgpre_sport", "Sport Motivation", "Sport", "intense gym spotlight dust particles, moody athletic atmosphere", "cinematic_push", 0.30),
        ("bgpre_documentary", "Documentary", "Story", "authentic textured landscape, natural film grain, observational framing", "pan_right", 0.25),
        ("bgpre_anime", "Anime Style", "Anime", "lush painted twilight sky with drifting clouds, glowing horizon, studio anime aesthetic", "slow_zoom_in", 0.20),
    ];

    let now = utc_now_iso();
    for (id, name, cat, tmpl, motion, dark) in presets {
        let settings = json!({
            "motion_effect": motion,
            "dark_overlay": dark,
            "vignette": true,
            "saturation": 1.12,
            "contrast": 1.08
        });
        conn.execute(
            "INSERT OR IGNORE INTO background_presets (id, name, category, prompt_template, settings, is_default, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
            params![id, name, cat, tmpl, settings.to_string(), now],
        )?;
    }
    Ok(())
}

fn seed_default_providers(conn: &Connection) -> BgResult<()> {
    let providers = [
        ("bgprov_pexels", "pexels", "stock", 1, json!({"base_url": "https://api.pexels.com/videos", "supports_portrait": true})),
        ("bgprov_pixabay", "pixabay", "stock", 1, json!({"base_url": "https://pixabay.com/api/videos/", "supports_portrait": true})),
        ("bgprov_openai_img", "openai_image", "ai_image", 1, json!({"model": "dall-e-3", "sizes": ["1024x1792", "1792x1024", "1024x1024"]})),
        ("bgprov_ai_video_compat", "ai_video_compat", "ai_video", 0, json!({"base_url": "", "model": "gen3a_turbo", "max_duration_s": 10, "resolutions": ["720p", "1080p"]})),
    ];
    let now = utc_now_iso();
    for (id, name, ptype, enabled, cfg) in providers {
        conn.execute(
            "INSERT OR IGNORE INTO background_provider_settings (id, provider_name, provider_type, enabled, configuration, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id, name, ptype, enabled, cfg.to_string(), now],
        )?;
    }
    Ok(())
}
