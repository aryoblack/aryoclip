-- Schema modul Professional AI Thumbnail Generator (non-destruktif, kompatibel dengan Rust & Python SQLite).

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
