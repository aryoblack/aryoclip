-- Voice Studio & AI Voice Cloning schema for AryoClip (SQLite, backward-compatible)

CREATE TABLE IF NOT EXISTS voice_profiles (
  id                TEXT PRIMARY KEY,
  name              TEXT NOT NULL,
  sample_path       TEXT NOT NULL,
  provider          TEXT NOT NULL DEFAULT 'edge-tts',
  provider_voice_id TEXT NOT NULL DEFAULT '',
  language          TEXT NOT NULL DEFAULT 'id',
  quality_score     INTEGER NOT NULL DEFAULT 0 CHECK (quality_score BETWEEN 0 AND 100),
  quality_report    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(quality_report)),
  duration_s        REAL NOT NULL DEFAULT 0,
  consent_confirmed INTEGER NOT NULL DEFAULT 0 CHECK (consent_confirmed IN (0,1)),
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS voiceover_projects (
  id               TEXT PRIMARY KEY,
  video_id         TEXT NOT NULL DEFAULT '',
  video_path       TEXT NOT NULL,
  voice_profile_id TEXT REFERENCES voice_profiles(id) ON DELETE SET NULL,
  project_name     TEXT NOT NULL,
  narration_style  TEXT NOT NULL DEFAULT 'Casual',
  language         TEXT NOT NULL DEFAULT 'id',
  mode             TEXT NOT NULL DEFAULT 'assisted',
  status           TEXT NOT NULL DEFAULT 'draft',
  progress_pct     REAL NOT NULL DEFAULT 0,
  progress_detail  TEXT NOT NULL DEFAULT '',
  analysis_data    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(analysis_data)),
  bgm_path         TEXT NOT NULL DEFAULT '',
  bgm_volume       REAL NOT NULL DEFAULT 0.18,
  mute_original    INTEGER NOT NULL DEFAULT 1 CHECK (mute_original IN (0,1)),
  error            TEXT NOT NULL DEFAULT '',
  created_at       TEXT NOT NULL,
  updated_at       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS voiceover_scripts (
  id          TEXT PRIMARY KEY,
  project_id  TEXT NOT NULL REFERENCES voiceover_projects(id) ON DELETE CASCADE,
  version     INTEGER NOT NULL DEFAULT 1,
  full_script TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS voiceover_segments (
  id                   TEXT PRIMARY KEY,
  project_id           TEXT NOT NULL REFERENCES voiceover_projects(id) ON DELETE CASCADE,
  script_id            TEXT NOT NULL REFERENCES voiceover_scripts(id) ON DELETE CASCADE,
  segment_index        INTEGER NOT NULL DEFAULT 0,
  start_time           REAL NOT NULL DEFAULT 0,
  end_time             REAL NOT NULL DEFAULT 0,
  scene_description    TEXT NOT NULL DEFAULT '',
  narration_text       TEXT NOT NULL DEFAULT '',
  emotion              TEXT NOT NULL DEFAULT 'neutral',
  speaking_instruction TEXT NOT NULL DEFAULT '',
  audio_path           TEXT NOT NULL DEFAULT '',
  audio_duration       REAL NOT NULL DEFAULT 0,
  effective_speed      REAL NOT NULL DEFAULT 1.0,
  sync_status          TEXT NOT NULL DEFAULT 'pending',
  generation_status    TEXT NOT NULL DEFAULT 'pending',
  error                TEXT NOT NULL DEFAULT '',
  created_at           TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS voiceover_exports (
  id            TEXT PRIMARY KEY,
  project_id    TEXT NOT NULL REFERENCES voiceover_projects(id) ON DELETE CASCADE,
  output_path   TEXT NOT NULL,
  srt_path      TEXT NOT NULL DEFAULT '',
  output_format TEXT NOT NULL DEFAULT 'mp4',
  duration      REAL NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'done',
  error         TEXT NOT NULL DEFAULT '',
  created_at    TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_vp_provider ON voice_profiles(provider);
CREATE INDEX IF NOT EXISTS idx_vop_status ON voiceover_projects(status);
CREATE INDEX IF NOT EXISTS idx_vop_profile ON voiceover_projects(voice_profile_id);
CREATE INDEX IF NOT EXISTS idx_vos_project ON voiceover_scripts(project_id);
CREATE INDEX IF NOT EXISTS idx_voseg_project ON voiceover_segments(project_id, segment_index);
CREATE INDEX IF NOT EXISTS idx_voseg_script ON voiceover_segments(script_id);
CREATE INDEX IF NOT EXISTS idx_voexp_project ON voiceover_exports(project_id);
