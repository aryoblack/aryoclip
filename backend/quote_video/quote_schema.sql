-- Schema modul AI Quote Video Generator (non-destruktif, kompatibel dengan AryoClip SQLite).

CREATE TABLE IF NOT EXISTS niches (
  id                   TEXT PRIMARY KEY,
  name                 TEXT NOT NULL,
  slug                 TEXT NOT NULL UNIQUE,
  description          TEXT NOT NULL DEFAULT '',
  language             TEXT NOT NULL DEFAULT 'id',
  tone                 TEXT NOT NULL DEFAULT 'inspirational',
  writing_instructions TEXT NOT NULL DEFAULT '',
  default_template_id  TEXT,
  default_visual_style TEXT NOT NULL DEFAULT 'dark_minimal',
  is_builtin           INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0,1)),
  is_active            INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)),
  created_at           TEXT NOT NULL,
  updated_at           TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS video_templates (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  slug        TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  is_builtin  INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0,1)),
  config_json TEXT NOT NULL CHECK (json_valid(config_json)),
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS quote_projects (
  id                 TEXT PRIMARY KEY,
  title              TEXT NOT NULL,
  niche_id           TEXT REFERENCES niches(id) ON DELETE SET NULL,
  topic              TEXT NOT NULL DEFAULT '',
  language           TEXT NOT NULL DEFAULT 'id',
  tone               TEXT NOT NULL DEFAULT 'inspirational',
  target_audience    TEXT NOT NULL DEFAULT 'umum',
  duration_s         INTEGER NOT NULL DEFAULT 30 CHECK (duration_s IN (15,30,45,60)),
  resolution         TEXT NOT NULL DEFAULT '1080x1920'
    CHECK (resolution IN ('1080x1920','720x1280','1080x1080','1920x1080')),
  template_id        TEXT REFERENCES video_templates(id) ON DELETE SET NULL,
  selected_quote     TEXT NOT NULL DEFAULT '',
  selected_hook      TEXT NOT NULL DEFAULT '',
  supporting_message TEXT NOT NULL DEFAULT '',
  closing_statement  TEXT NOT NULL DEFAULT '',
  script_text        TEXT NOT NULL DEFAULT '',
  voice_config       TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(voice_config)),
  subtitle_config    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(subtitle_config)),
  visual_config      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(visual_config)),
  audio_path         TEXT NOT NULL DEFAULT '',
  status             TEXT NOT NULL DEFAULT 'draft'
    CHECK (status IN ('draft','ready','rendering','completed','failed')),
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_projects_updated_idx ON quote_projects (updated_at DESC);

CREATE TABLE IF NOT EXISTS quote_variations (
  id                 TEXT PRIMARY KEY,
  project_id         TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  quote_text         TEXT NOT NULL,
  hook               TEXT NOT NULL DEFAULT '',
  supporting_message TEXT NOT NULL DEFAULT '',
  closing_statement  TEXT NOT NULL DEFAULT '',
  suggested_title    TEXT NOT NULL DEFAULT '',
  is_selected        INTEGER NOT NULL DEFAULT 0 CHECK (is_selected IN (0,1)),
  created_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_variations_proj_idx ON quote_variations (project_id);

CREATE TABLE IF NOT EXISTS quote_scenes (
  id              TEXT PRIMARY KEY,
  project_id      TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  scene_number    INTEGER NOT NULL,
  duration_s      REAL NOT NULL,
  hook            TEXT NOT NULL DEFAULT '',
  quote_text      TEXT NOT NULL DEFAULT '',
  narration       TEXT NOT NULL DEFAULT '',
  subtitle        TEXT NOT NULL DEFAULT '',
  suggested_visual TEXT NOT NULL DEFAULT '',
  text_animation  TEXT NOT NULL DEFAULT 'fade',
  transition      TEXT NOT NULL DEFAULT 'crossfade',
  created_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_scenes_proj_idx ON quote_scenes (project_id, scene_number);

CREATE TABLE IF NOT EXISTS media_assets (
  id             TEXT PRIMARY KEY,
  name           TEXT NOT NULL,
  media_type     TEXT NOT NULL CHECK (media_type IN ('image','video','audio')),
  file_path      TEXT NOT NULL,
  source_type    TEXT NOT NULL CHECK (source_type IN ('upload','ai_generated','stock','builtin')),
  provider       TEXT NOT NULL DEFAULT 'local',
  license_status TEXT NOT NULL DEFAULT 'unverified' CHECK (license_status IN ('verified','unverified','cc_by')),
  attribution    TEXT NOT NULL DEFAULT '',
  metadata_json  TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
  created_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS project_assets (
  id         TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  asset_id   TEXT NOT NULL REFERENCES media_assets(id) ON DELETE CASCADE,
  role       TEXT NOT NULL CHECK (role IN ('background','music','overlay')),
  crop_json  TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(crop_json)),
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_proj_assets_idx ON project_assets (project_id, role);

CREATE TABLE IF NOT EXISTS render_jobs (
  id           TEXT PRIMARY KEY,
  project_id   TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  status       TEXT NOT NULL CHECK (status IN ('pending','processing','completed','failed','cancelled')),
  progress     REAL NOT NULL DEFAULT 0,
  current_step TEXT NOT NULL DEFAULT 'queued',
  error        TEXT,
  started_at   TEXT,
  completed_at TEXT,
  created_at   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_jobs_proj_idx ON render_jobs (project_id, status);

CREATE TABLE IF NOT EXISTS render_outputs (
  id         TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES quote_projects(id) ON DELETE CASCADE,
  job_id     TEXT REFERENCES render_jobs(id) ON DELETE SET NULL,
  file_path  TEXT NOT NULL,
  resolution TEXT NOT NULL,
  duration_s REAL NOT NULL DEFAULT 0,
  size_bytes INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS qv_outputs_proj_idx ON render_outputs (project_id, created_at DESC);

UPDATE render_jobs
SET status='failed', current_step='interrupted', error='Render terputus saat aplikasi ditutup'
WHERE status IN ('pending','processing');
