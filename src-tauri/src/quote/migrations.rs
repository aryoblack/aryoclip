//! Additive, versioned SQLite migrations for the AI Quote Video Generator subsystem.
//!
//! Preserves 100% of existing AryoClip tables and data (WAL mode, foreign_keys ON,
//! busy_timeout 30000), including compatibility with legacy `backend/quote_video/quote_schema.sql`
//! tables (`quote_projects` and `quote_scenes`).

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};

use crate::quote::{utc_now_iso, QuoteResult};

pub struct QuoteMigration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const QUOTE_MIGRATIONS: &[QuoteMigration] = &[QuoteMigration {
    version: 1,
    name: "001_quote_video_generator_core",
    sql: r#"
CREATE TABLE IF NOT EXISTS quote_projects (
  id                 TEXT PRIMARY KEY,
  title              TEXT NOT NULL,
  niche_id           TEXT,
  topic              TEXT NOT NULL DEFAULT '',
  language           TEXT NOT NULL DEFAULT 'Indonesia',
  tone               TEXT NOT NULL DEFAULT 'inspirational',
  target_audience    TEXT NOT NULL DEFAULT 'umum',
  duration_s         INTEGER NOT NULL DEFAULT 30,
  resolution         TEXT NOT NULL DEFAULT '1080x1920',
  template_id        TEXT,
  quote_template_id  TEXT,
  selected_quote     TEXT NOT NULL DEFAULT '',
  selected_hook      TEXT NOT NULL DEFAULT '',
  supporting_message TEXT NOT NULL DEFAULT '',
  closing_statement  TEXT NOT NULL DEFAULT '',
  script_text        TEXT NOT NULL DEFAULT '',
  voice_config       TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(voice_config)),
  subtitle_config    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(subtitle_config)),
  visual_config      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(visual_config)),
  audio_path         TEXT NOT NULL DEFAULT '',
  status             TEXT NOT NULL DEFAULT 'draft',
  niche              TEXT NOT NULL DEFAULT 'Motivasi',
  theme              TEXT NOT NULL DEFAULT 'Inspirational',
  video_ratio        TEXT NOT NULL DEFAULT '9:16',
  visual_style       TEXT NOT NULL DEFAULT 'Cinematic',
  voice_preset       TEXT NOT NULL DEFAULT 'Male',
  subtitle_style     TEXT NOT NULL DEFAULT 'karaoke_style',
  music_style        TEXT NOT NULL DEFAULT 'Emotional',
  duration_custom_s  INTEGER NOT NULL DEFAULT 30,
  metadata_json      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
  deleted_at         TEXT,
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_projects_updated ON quote_projects (updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_quote_projects_niche ON quote_projects (niche, deleted_at);

CREATE TABLE IF NOT EXISTS quote_items (
  id                 TEXT PRIMARY KEY,
  project_id         TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  quote_text         TEXT NOT NULL,
  hook               TEXT NOT NULL DEFAULT '',
  main_message       TEXT NOT NULL DEFAULT '',
  closing            TEXT NOT NULL DEFAULT '',
  caption            TEXT NOT NULL DEFAULT '',
  hashtags_json      TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(hashtags_json)),
  suggested_title    TEXT NOT NULL DEFAULT '',
  emotional_category TEXT NOT NULL DEFAULT 'Inspirational',
  suggested_visual   TEXT NOT NULL DEFAULT 'Cinematic',
  suggested_music    TEXT NOT NULL DEFAULT 'Emotional',
  is_selected        INTEGER NOT NULL DEFAULT 0 CHECK (is_selected IN (0, 1)),
  deleted_at         TEXT,
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_items_project ON quote_items (project_id, is_selected DESC);

CREATE TABLE IF NOT EXISTS quote_storyboards (
  id               TEXT PRIMARY KEY,
  project_id       TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  quote_item_id    TEXT REFERENCES quote_items(id) ON DELETE SET NULL,
  total_duration_s REAL NOT NULL DEFAULT 30.0,
  scene_count      INTEGER NOT NULL DEFAULT 0,
  deleted_at       TEXT,
  created_at       TEXT NOT NULL,
  updated_at       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_storyboards_project ON quote_storyboards (project_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS quote_scenes (
  id                TEXT PRIMARY KEY,
  project_id        TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  scene_number      INTEGER NOT NULL,
  duration_s        REAL NOT NULL,
  hook              TEXT NOT NULL DEFAULT '',
  quote_text        TEXT NOT NULL DEFAULT '',
  narration         TEXT NOT NULL DEFAULT '',
  subtitle          TEXT NOT NULL DEFAULT '',
  suggested_visual  TEXT NOT NULL DEFAULT '',
  text_animation    TEXT NOT NULL DEFAULT 'fade_in',
  transition        TEXT NOT NULL DEFAULT 'crossfade',
  storyboard_id     TEXT REFERENCES quote_storyboards(id) ON DELETE CASCADE,
  start_s           REAL NOT NULL DEFAULT 0.0,
  end_s             REAL NOT NULL DEFAULT 5.0,
  background_visual TEXT NOT NULL DEFAULT '',
  text_position     TEXT NOT NULL DEFAULT 'center',
  music_cue         TEXT NOT NULL DEFAULT 'steady',
  voice_segment     TEXT NOT NULL DEFAULT '',
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_quote_scenes_project ON quote_scenes (project_id, scene_number);
CREATE INDEX IF NOT EXISTS idx_quote_scenes_storyboard ON quote_scenes (storyboard_id, scene_number);

CREATE TABLE IF NOT EXISTS quote_templates (
  id               TEXT PRIMARY KEY,
  name             TEXT NOT NULL,
  category         TEXT NOT NULL DEFAULT 'Motivation',
  background_style TEXT NOT NULL DEFAULT 'Cinematic',
  font             TEXT NOT NULL DEFAULT 'Poppins-ExtraBold',
  text_animation   TEXT NOT NULL DEFAULT 'cinematic_reveal',
  transition       TEXT NOT NULL DEFAULT 'crossfade',
  music_style      TEXT NOT NULL DEFAULT 'Emotional',
  subtitle_style   TEXT NOT NULL DEFAULT 'karaoke_style',
  color_palette    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(color_palette)),
  video_ratio      TEXT NOT NULL DEFAULT '9:16',
  is_builtin       INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  deleted_at       TEXT,
  created_at       TEXT NOT NULL,
  updated_at       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_templates_category ON quote_templates (category, deleted_at);

CREATE TABLE IF NOT EXISTS quote_assets (
  id            TEXT PRIMARY KEY,
  project_id    TEXT REFERENCES quote_projects(id) ON DELETE SET NULL,
  name          TEXT NOT NULL,
  asset_type    TEXT NOT NULL CHECK (asset_type IN ('image', 'video', 'audio', 'voice')),
  source_type   TEXT NOT NULL CHECK (source_type IN ('local', 'online_stock', 'ai_generated', 'procedural')),
  provider      TEXT NOT NULL DEFAULT 'local',
  file_path     TEXT NOT NULL,
  source_url    TEXT NOT NULL DEFAULT '',
  license_info  TEXT NOT NULL DEFAULT 'User owned / local asset',
  category      TEXT NOT NULL DEFAULT 'general',
  duration_s    REAL NOT NULL DEFAULT 0.0,
  metadata_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
  deleted_at    TEXT,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_assets_type ON quote_assets (asset_type, category, deleted_at);
CREATE INDEX IF NOT EXISTS idx_quote_assets_project ON quote_assets (project_id);

CREATE TABLE IF NOT EXISTS quote_voice_profiles (
  id                TEXT PRIMARY KEY,
  name              TEXT NOT NULL,
  gender            TEXT NOT NULL DEFAULT 'male',
  style             TEXT NOT NULL DEFAULT 'emotional',
  language          TEXT NOT NULL DEFAULT 'Indonesia',
  provider          TEXT NOT NULL DEFAULT 'system_tts',
  provider_voice_id TEXT NOT NULL DEFAULT '',
  speed             REAL NOT NULL DEFAULT 1.0,
  pitch             INTEGER NOT NULL DEFAULT 0,
  sample_path       TEXT NOT NULL DEFAULT '',
  consent_confirmed INTEGER NOT NULL DEFAULT 0 CHECK (consent_confirmed IN (0, 1)),
  is_builtin        INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  deleted_at        TEXT,
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_voice_profiles_lang ON quote_voice_profiles (language, deleted_at);

CREATE TABLE IF NOT EXISTS quote_render_jobs (
  id            TEXT PRIMARY KEY,
  batch_id      TEXT,
  project_id    TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  quote_item_id TEXT REFERENCES quote_items(id) ON DELETE SET NULL,
  status        TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending', 'generating_quote', 'generating_voice', 'preparing_visual', 'rendering', 'completed', 'failed', 'cancelled')),
  progress      REAL NOT NULL DEFAULT 0.0,
  current_step  TEXT NOT NULL DEFAULT 'Queued',
  output_path   TEXT NOT NULL DEFAULT '',
  voice_path    TEXT NOT NULL DEFAULT '',
  subtitle_path TEXT NOT NULL DEFAULT '',
  visual_path   TEXT NOT NULL DEFAULT '',
  music_path    TEXT NOT NULL DEFAULT '',
  error_message TEXT,
  retry_count   INTEGER NOT NULL DEFAULT 0,
  started_at    TEXT,
  completed_at  TEXT,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_render_jobs_status ON quote_render_jobs (status, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_quote_render_jobs_batch ON quote_render_jobs (batch_id, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_quote_render_jobs_project ON quote_render_jobs (project_id, created_at DESC);

CREATE TABLE IF NOT EXISTS quote_render_logs (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id     TEXT NOT NULL REFERENCES quote_render_jobs(id) ON DELETE CASCADE,
  level      TEXT NOT NULL DEFAULT 'info' CHECK (level IN ('debug', 'info', 'warn', 'error')),
  stage      TEXT NOT NULL DEFAULT 'pipeline',
  message    TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_render_logs_job ON quote_render_logs (job_id, id ASC);

CREATE TABLE IF NOT EXISTS quote_generation_history (
  id          TEXT PRIMARY KEY,
  project_id  TEXT REFERENCES quote_projects(id) ON DELETE SET NULL,
  niche       TEXT NOT NULL,
  theme       TEXT NOT NULL,
  language    TEXT NOT NULL,
  quote_hash  TEXT NOT NULL,
  quote_text  TEXT NOT NULL,
  output_path TEXT NOT NULL DEFAULT '',
  status      TEXT NOT NULL DEFAULT 'generated',
  created_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_quote_gen_history_hash ON quote_generation_history (quote_hash);
CREATE INDEX IF NOT EXISTS idx_quote_gen_history_created ON quote_generation_history (created_at DESC);
"#,
}];

pub fn open_db(db_path: &Path) -> QuoteResult<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    configure_connection(&conn)?;
    Ok(conn)
}

pub fn configure_connection(conn: &Connection) -> QuoteResult<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 30000;
         PRAGMA synchronous = NORMAL;",
    )?;
    Ok(())
}

fn existing_columns(conn: &Connection, table: &str) -> QuoteResult<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
    let mut cols = HashSet::new();
    for name in rows.flatten() {
        cols.insert(name);
    }
    Ok(cols)
}

/// Safely adds additive columns to pre-existing `quote_projects` / `quote_scenes` tables
/// created by the legacy Python `quote_schema.sql`, without dropping or losing any rows.
fn upgrade_legacy_quote_tables(conn: &Connection) -> QuoteResult<()> {
    let qp_cols = existing_columns(conn, "quote_projects")?;
    if !qp_cols.is_empty() {
        let additions = [
            ("niche", "TEXT NOT NULL DEFAULT 'Motivasi'"),
            ("theme", "TEXT NOT NULL DEFAULT 'Inspirational'"),
            ("video_ratio", "TEXT NOT NULL DEFAULT '9:16'"),
            ("visual_style", "TEXT NOT NULL DEFAULT 'Cinematic'"),
            ("voice_preset", "TEXT NOT NULL DEFAULT 'Male'"),
            ("subtitle_style", "TEXT NOT NULL DEFAULT 'karaoke_style'"),
            ("music_style", "TEXT NOT NULL DEFAULT 'Emotional'"),
            ("duration_custom_s", "INTEGER NOT NULL DEFAULT 30"),
            ("metadata_json", "TEXT NOT NULL DEFAULT '{}'"),
            ("quote_template_id", "TEXT"),
            ("deleted_at", "TEXT"),
        ];
        for (col, ddl) in additions {
            if !qp_cols.contains(col) {
                conn.execute(&format!("ALTER TABLE quote_projects ADD COLUMN {col} {ddl}"), [])?;
            }
        }
    }

    let qs_cols = existing_columns(conn, "quote_scenes")?;
    if !qs_cols.is_empty() {
        let additions = [
            ("storyboard_id", "TEXT"),
            ("start_s", "REAL NOT NULL DEFAULT 0.0"),
            ("end_s", "REAL NOT NULL DEFAULT 5.0"),
            ("background_visual", "TEXT NOT NULL DEFAULT ''"),
            ("text_position", "TEXT NOT NULL DEFAULT 'center'"),
            ("music_cue", "TEXT NOT NULL DEFAULT 'steady'"),
            ("voice_segment", "TEXT NOT NULL DEFAULT ''"),
            ("updated_at", "TEXT NOT NULL DEFAULT ''"),
        ];
        for (col, ddl) in additions {
            if !qs_cols.contains(col) {
                conn.execute(&format!("ALTER TABLE quote_scenes ADD COLUMN {col} {ddl}"), [])?;
            }
        }
    }
    Ok(())
}

/// Applies all pending quote migrations atomically without touching existing data.
pub fn run_migrations(conn: &mut Connection) -> QuoteResult<Vec<i64>> {
    configure_connection(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS quote_schema_migrations (
           version    INTEGER PRIMARY KEY,
           name       TEXT NOT NULL,
           applied_at TEXT NOT NULL
         );",
    )?;

    let mut applied_now = Vec::new();
    for m in QUOTE_MIGRATIONS {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM quote_schema_migrations WHERE version = ?1",
            params![m.version],
            |r| r.get(0),
        )?;
        if exists > 0 {
            continue;
        }
        let tx = conn.transaction()?;
        upgrade_legacy_quote_tables(&tx)?;
        tx.execute_batch(m.sql)?;
        tx.execute(
            "INSERT INTO quote_schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![m.version, m.name, utc_now_iso()],
        )?;
        tx.commit()?;
        applied_now.push(m.version);
    }

    seed_builtin_templates(conn)?;
    seed_builtin_voice_profiles(conn)?;

    // Ensure `quote_template_id` exists even on DBs that already applied v1 before this hotfix
    // (avoids colliding with legacy Python `quote_projects.template_id REFERENCES video_templates(id)`).
    let qp_cols = existing_columns(conn, "quote_projects")?;
    if !qp_cols.is_empty() && !qp_cols.contains("quote_template_id") {
        conn.execute("ALTER TABLE quote_projects ADD COLUMN quote_template_id TEXT", [])?;
    }
    Ok(applied_now)
}

fn seed_builtin_templates(conn: &Connection) -> QuoteResult<()> {
    let now = utc_now_iso();
    let templates = [
        (
            "tpl_motivational_cinematic",
            "Motivational Cinematic",
            "Motivasi",
            "Cinematic",
            "Poppins-ExtraBold",
            "cinematic_reveal",
            "crossfade",
            "Cinematic",
            "karaoke_style",
            r##"{"primary":"#FFFFFF","accent":"#F59E0B","bg_top":"#0B1020","bg_bottom":"#1D2B4A","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_dark_motivation",
            "Dark Motivation",
            "Kesuksesan",
            "Dark aesthetic",
            "Anton",
            "zoom_in",
            "fade",
            "Emotional",
            "highlight_keyword",
            r##"{"primary":"#F8FAFC","accent":"#EF4444","bg_top":"#050507","bg_bottom":"#18181B","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_luxury_quote",
            "Luxury Quote",
            "Bisnis",
            "Luxury",
            "BebasNeue",
            "fade_in",
            "crossfade",
            "Piano",
            "sentence_by_sentence",
            r##"{"primary":"#FEF3C7","accent":"#D97706","bg_top":"#0C0A09","bg_bottom":"#292524","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_emotional_story",
            "Emotional Story",
            "Kehidupan",
            "Cinematic",
            "Poppins-SemiBold",
            "blur_reveal",
            "dissolve",
            "Emotional",
            "word_by_word",
            r##"{"primary":"#F1F5F9","accent":"#38BDF8","bg_top":"#0F172A","bg_bottom":"#1E293B","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_islamic_reminder",
            "Islamic Reminder",
            "Islami",
            "Nature",
            "Poppins-ExtraBold",
            "slide_up",
            "crossfade",
            "Ambient",
            "sentence_by_sentence",
            r##"{"primary":"#ECFDF5","accent":"#10B981","bg_top":"#042F2E","bg_bottom":"#064E3B","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_nature_inspiration",
            "Nature Inspiration",
            "Self Improvement",
            "Nature",
            "Poppins-SemiBold",
            "word_reveal",
            "crossfade",
            "Inspirational",
            "karaoke_style",
            r##"{"primary":"#FFFFFF","accent":"#34D399","bg_top":"#052E16","bg_bottom":"#14532D","shadow":"#000000"}"##,
            "9:16",
        ),
        (
            "tpl_minimalist_quote",
            "Minimalist Quote",
            "Pendidikan",
            "Minimalist",
            "ArchivoBlack",
            "typewriter",
            "fade",
            "Piano",
            "sentence_by_sentence",
            r##"{"primary":"#FFFFFF","accent":"#A855F7","bg_top":"#111827","bg_bottom":"#1F2937","shadow":"#000000"}"##,
            "1:1",
        ),
        (
            "tpl_business_mindset",
            "Business Mindset",
            "Keuangan",
            "Urban",
            "Anton",
            "highlight_animation",
            "slide",
            "Cinematic",
            "highlight_keyword",
            r##"{"primary":"#FFFFFF","accent":"#22C55E","bg_top":"#090D16","bg_bottom":"#1E293B","shadow":"#000000"}"##,
            "9:16",
        ),
    ];

    for (id, name, cat, bg, font, anim, trans, music, sub, palette, ratio) in templates {
        conn.execute(
            "INSERT OR IGNORE INTO quote_templates
             (id, name, category, background_style, font, text_animation, transition, music_style,
              subtitle_style, color_palette, video_ratio, is_builtin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,1,?12,?12)",
            params![id, name, cat, bg, font, anim, trans, music, sub, palette, ratio, now],
        )?;
    }
    Ok(())
}

fn seed_builtin_voice_profiles(conn: &Connection) -> QuoteResult<()> {
    let now = utc_now_iso();
    let profiles = [
        ("vp_male_deep", "Male Deep", "male", "deep", "Indonesia", "system_tts", "male_deep", 0.94f32, -2i32),
        ("vp_male_std", "Male", "male", "neutral", "Indonesia", "system_tts", "male", 1.0, 0),
        ("vp_female_soft", "Female Soft", "female", "soft", "Indonesia", "system_tts", "female_soft", 0.96, 1),
        ("vp_female_std", "Female", "female", "neutral", "Indonesia", "system_tts", "female", 1.0, 0),
        ("vp_emotional", "Emotional Narrator", "male", "emotional", "Indonesia", "system_tts", "emotional", 0.92, -1),
        ("vp_energetic", "Energetic Host", "female", "energetic", "Indonesia", "system_tts", "energetic", 1.08, 1),
        ("vp_en_deep", "English Deep Voice", "male", "deep", "English", "system_tts", "en_male_deep", 0.95, -2),
        ("vp_ar_calm", "Arabic Spiritual Calm", "male", "soft", "Arabic", "system_tts", "ar_male_calm", 0.93, -1),
    ];
    for (id, name, gender, style, lang, provider, pvid, speed, pitch) in profiles {
        conn.execute(
            "INSERT OR IGNORE INTO quote_voice_profiles
             (id, name, gender, style, language, provider, provider_voice_id, speed, pitch,
              sample_path, consent_confirmed, is_builtin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'',1,1,?10,?10)",
            params![id, name, gender, style, lang, provider, pvid, speed, pitch, now],
        )?;
    }
    Ok(())
}
