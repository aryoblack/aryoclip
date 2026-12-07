//! Additive, versioned SQLite migrations for the AI Thumbnail Generator subsystem.
//! Preserves 100% of existing AryoClip tables and data (WAL mode, foreign_keys ON, busy_timeout 30000).

use std::path::Path;

use rusqlite::{params, Connection};

use crate::thumbnail::presets::all_presets;
use crate::thumbnail::{utc_now_iso, ThumbnailResult};

pub struct ThumbnailMigration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const THUMBNAIL_MIGRATIONS: &[ThumbnailMigration] = &[ThumbnailMigration {
    version: 1,
    name: "001_thumbnail_generator_core",
    sql: r#"
CREATE TABLE IF NOT EXISTS thumbnail_projects (
  id            TEXT PRIMARY KEY,
  video_id      TEXT NOT NULL,
  title         TEXT NOT NULL DEFAULT '',
  niche         TEXT NOT NULL DEFAULT 'custom',
  status        TEXT NOT NULL DEFAULT 'draft'
    CHECK (status IN ('draft', 'generating', 'ready', 'exported', 'failed', 'cancelled')),
  metadata_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_thumbnail_projects_video ON thumbnail_projects (video_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_thumbnail_projects_updated ON thumbnail_projects (updated_at DESC);

CREATE TABLE IF NOT EXISTS thumbnail_variations (
  id             TEXT PRIMARY KEY,
  project_id     TEXT NOT NULL REFERENCES thumbnail_projects(id) ON DELETE CASCADE,
  variation_type TEXT NOT NULL,
  image_path     TEXT NOT NULL DEFAULT '',
  design_config  TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(design_config)),
  ai_prompt      TEXT NOT NULL DEFAULT '',
  is_selected    INTEGER NOT NULL DEFAULT 0 CHECK (is_selected IN (0, 1)),
  created_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_thumbnail_variations_project ON thumbnail_variations (project_id, is_selected DESC);

CREATE TABLE IF NOT EXISTS thumbnail_templates (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL,
  niche           TEXT NOT NULL,
  template_config TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(template_config)),
  preview_path    TEXT NOT NULL DEFAULT '',
  is_active       INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
  created_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_thumbnail_templates_niche ON thumbnail_templates (niche, is_active);

CREATE TABLE IF NOT EXISTS thumbnail_assets (
  id         TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES thumbnail_projects(id) ON DELETE CASCADE,
  asset_type TEXT NOT NULL
    CHECK (asset_type IN ('frame_candidate', 'custom_background', 'subject_image', 'overlay', 'ai_generated', 'export')),
  asset_path TEXT NOT NULL,
  metadata   TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata)),
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_thumbnail_assets_project ON thumbnail_assets (project_id, asset_type);

CREATE TABLE IF NOT EXISTS thumbnail_generation_cache (
  cache_key  TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES thumbnail_projects(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL
);
"#,
}];

pub fn open_db(db_path: &Path) -> ThumbnailResult<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    configure_connection(&conn)?;
    Ok(conn)
}

pub fn configure_connection(conn: &Connection) -> ThumbnailResult<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 30000;
         PRAGMA synchronous = NORMAL;",
    )?;
    Ok(())
}

/// Applies all pending thumbnail migrations atomically without touching existing data.
pub fn run_migrations(conn: &mut Connection) -> ThumbnailResult<Vec<i64>> {
    configure_connection(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS thumbnail_schema_migrations (
            version    INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;

    let mut applied = Vec::new();
    for m in THUMBNAIL_MIGRATIONS {
        let already: Option<i64> = conn
            .query_row(
                "SELECT version FROM thumbnail_schema_migrations WHERE version = ?1",
                params![m.version],
                |r| r.get(0),
            )
            .ok();
        if already.is_some() {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(m.sql)?;
        tx.execute(
            "INSERT INTO thumbnail_schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![m.version, m.name, utc_now_iso()],
        )?;
        tx.commit()?;
        applied.push(m.version);
    }

    seed_builtin_templates(conn)?;
    Ok(applied)
}

/// Seeds the 12 niche templates into `thumbnail_templates` idempotently.
pub fn seed_builtin_templates(conn: &Connection) -> ThumbnailResult<()> {
    let now = utc_now_iso();
    for preset in all_presets() {
        let id = format!("builtin-tpl-{}", preset.summary.id.as_str());
        let cfg_json = serde_json::to_string(&preset.default_design)?;
        conn.execute(
            "INSERT OR IGNORE INTO thumbnail_templates
                (id, name, niche, template_config, preview_path, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4, '', 1, ?5)",
            params![
                id,
                format!("{} Studio Preset", preset.summary.name),
                preset.summary.id.as_str(),
                cfg_json,
                now
            ],
        )?;
    }
    Ok(())
}
