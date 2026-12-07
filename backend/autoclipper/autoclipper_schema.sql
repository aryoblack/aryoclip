-- Schema modul AI Auto Clipper (non-destruktif, kompatibel dengan AryoClip SQLite).

CREATE TABLE IF NOT EXISTS campaigns (
  id                    TEXT PRIMARY KEY,
  name                  TEXT NOT NULL,
  description           TEXT NOT NULL DEFAULT '',
  status                TEXT NOT NULL DEFAULT 'draft'
    CHECK (status IN ('draft','active','paused','completed')),
  schedule_cron         TEXT NOT NULL DEFAULT '',
  target_platforms_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(target_platforms_json)),
  output_limit          INTEGER NOT NULL DEFAULT 5 CHECK (output_limit BETWEEN 1 AND 30),
  created_at            TEXT NOT NULL,
  updated_at            TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_campaigns_status_idx ON campaigns (status, updated_at DESC);

CREATE TABLE IF NOT EXISTS campaign_rules (
  id                     TEXT PRIMARY KEY,
  campaign_id            TEXT NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
  min_duration_s         INTEGER NOT NULL DEFAULT 20,
  max_duration_s         INTEGER NOT NULL DEFAULT 60,
  required_hashtags_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(required_hashtags_json)),
  required_mentions_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(required_mentions_json)),
  editing_rules_json     TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(editing_rules_json)),
  qc_strict              INTEGER NOT NULL DEFAULT 1 CHECK (qc_strict IN (0,1)),
  updated_at             TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_rules_campaign_idx ON campaign_rules (campaign_id);

CREATE TABLE IF NOT EXISTS campaign_sources (
  id               TEXT PRIMARY KEY,
  campaign_id      TEXT NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
  source_type      TEXT NOT NULL CHECK (source_type IN ('url','file','channel')),
  source_uri       TEXT NOT NULL,
  session_id       TEXT REFERENCES sessions(id) ON DELETE SET NULL,
  license_verified INTEGER NOT NULL DEFAULT 0 CHECK (license_verified IN (0,1)),
  status           TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending','processing','done','failed')),
  last_checked_at  TEXT,
  created_at       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_sources_campaign_idx ON campaign_sources (campaign_id, status);

CREATE TABLE IF NOT EXISTS ai_analyses (
  id          TEXT PRIMARY KEY,
  session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  campaign_id TEXT REFERENCES campaigns(id) ON DELETE SET NULL,
  provider    TEXT NOT NULL,
  model       TEXT NOT NULL,
  summary     TEXT NOT NULL DEFAULT '',
  topics_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(topics_json)),
  status      TEXT NOT NULL DEFAULT 'completed' CHECK (status IN ('pending','completed','failed')),
  created_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_analyses_session_idx ON ai_analyses (session_id, created_at DESC);

CREATE TABLE IF NOT EXISTS ai_segments (
  id                 TEXT PRIMARY KEY,
  analysis_id        TEXT NOT NULL REFERENCES ai_analyses(id) ON DELETE CASCADE,
  start_s            REAL NOT NULL,
  end_s              REAL NOT NULL,
  topic              TEXT NOT NULL DEFAULT '',
  hook_text          TEXT NOT NULL DEFAULT '',
  storytelling_role  TEXT NOT NULL DEFAULT 'body',
  context_note       TEXT NOT NULL DEFAULT '',
  transcript_excerpt TEXT NOT NULL DEFAULT '',
  interesting_score  REAL NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS ac_segments_analysis_idx ON ai_segments (analysis_id, start_s);

CREATE TABLE IF NOT EXISTS clip_candidates (
  id           TEXT PRIMARY KEY,
  analysis_id  TEXT NOT NULL REFERENCES ai_analyses(id) ON DELETE CASCADE,
  campaign_id  TEXT REFERENCES campaigns(id) ON DELETE SET NULL,
  clip_id      TEXT REFERENCES clips(id) ON DELETE SET NULL,
  start_s      REAL NOT NULL,
  end_s        REAL NOT NULL,
  is_duplicate INTEGER NOT NULL DEFAULT 0 CHECK (is_duplicate IN (0,1)),
  rank_order   INTEGER NOT NULL DEFAULT 1,
  status       TEXT NOT NULL DEFAULT 'candidate'
    CHECK (status IN ('candidate','approved','rejected','rendered')),
  created_at   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_candidates_analysis_idx ON clip_candidates (analysis_id, rank_order);

CREATE TABLE IF NOT EXISTS ai_scoring (
  id            TEXT PRIMARY KEY,
  candidate_id  TEXT NOT NULL REFERENCES clip_candidates(id) ON DELETE CASCADE,
  hook_score    REAL NOT NULL DEFAULT 0,
  context_score REAL NOT NULL DEFAULT 0,
  flow_score    REAL NOT NULL DEFAULT 0,
  value_score   REAL NOT NULL DEFAULT 0,
  total_score   REAL NOT NULL DEFAULT 0,
  rationale     TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS ac_scoring_candidate_idx ON ai_scoring (candidate_id);

CREATE TABLE IF NOT EXISTS clip_metadata (
  id             TEXT PRIMARY KEY,
  clip_id        TEXT REFERENCES clips(id) ON DELETE CASCADE,
  candidate_id   TEXT REFERENCES clip_candidates(id) ON DELETE CASCADE,
  title          TEXT NOT NULL DEFAULT '',
  caption        TEXT NOT NULL DEFAULT '',
  hashtags_json  TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(hashtags_json)),
  description    TEXT NOT NULL DEFAULT '',
  cta            TEXT NOT NULL DEFAULT '',
  thumbnail_text TEXT NOT NULL DEFAULT '',
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_metadata_clip_idx ON clip_metadata (clip_id);

CREATE TABLE IF NOT EXISTS clip_templates (
  id                 TEXT PRIMARY KEY,
  name               TEXT NOT NULL,
  slug               TEXT NOT NULL UNIQUE,
  aspect_ratio       TEXT NOT NULL DEFAULT '9:16',
  preset_config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(preset_config_json)),
  is_builtin         INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0,1)),
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS publishing_accounts (
  id                  TEXT PRIMARY KEY,
  platform            TEXT NOT NULL CHECK (platform IN ('youtube','tiktok','instagram')),
  account_label       TEXT NOT NULL,
  external_account_id TEXT NOT NULL DEFAULT '',
  keyring_ref         TEXT NOT NULL,
  scopes              TEXT NOT NULL DEFAULT '',
  status              TEXT NOT NULL DEFAULT 'connected' CHECK (status IN ('connected','expired','revoked')),
  expires_at          TEXT,
  created_at          TEXT NOT NULL,
  updated_at          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS publishing_jobs (
  id              TEXT PRIMARY KEY,
  clip_id         TEXT REFERENCES clips(id) ON DELETE SET NULL,
  account_id      TEXT NOT NULL REFERENCES publishing_accounts(id) ON DELETE CASCADE,
  platform        TEXT NOT NULL CHECK (platform IN ('youtube','tiktok','instagram')),
  scheduled_at    TEXT,
  status          TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending','running','retry_wait','completed','failed','cancelled')),
  attempts        INTEGER NOT NULL DEFAULT 0,
  max_attempts    INTEGER NOT NULL DEFAULT 3,
  idempotency_key TEXT NOT NULL UNIQUE,
  payload_json    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(payload_json)),
  last_error      TEXT,
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_pub_jobs_status_idx ON publishing_jobs (status, scheduled_at);

CREATE TABLE IF NOT EXISTS publishing_logs (
  id            TEXT PRIMARY KEY,
  job_id        TEXT NOT NULL REFERENCES publishing_jobs(id) ON DELETE CASCADE,
  level         TEXT NOT NULL DEFAULT 'info' CHECK (level IN ('info','warning','error')),
  message       TEXT NOT NULL,
  response_code INTEGER,
  created_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_pub_logs_job_idx ON publishing_logs (job_id, created_at);

CREATE TABLE IF NOT EXISTS clip_analytics (
  id                TEXT PRIMARY KEY,
  publishing_job_id TEXT REFERENCES publishing_jobs(id) ON DELETE SET NULL,
  platform          TEXT NOT NULL CHECK (platform IN ('youtube','tiktok','instagram')),
  external_video_id TEXT NOT NULL DEFAULT '',
  views             INTEGER NOT NULL DEFAULT 0,
  likes             INTEGER NOT NULL DEFAULT 0,
  comments          INTEGER NOT NULL DEFAULT 0,
  shares            INTEGER NOT NULL DEFAULT 0,
  estimated_revenue REAL NOT NULL DEFAULT 0,
  fetched_at        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_analytics_job_idx ON clip_analytics (publishing_job_id, fetched_at DESC);

CREATE TABLE IF NOT EXISTS ai_usage_logs (
  id                 TEXT PRIMARY KEY,
  provider           TEXT NOT NULL,
  model              TEXT NOT NULL,
  operation          TEXT NOT NULL DEFAULT 'chat',
  prompt_tokens      INTEGER NOT NULL DEFAULT 0,
  completion_tokens  INTEGER NOT NULL DEFAULT 0,
  total_tokens       INTEGER NOT NULL DEFAULT 0,
  estimated_cost_usd REAL NOT NULL DEFAULT 0,
  session_id         TEXT,
  created_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_usage_created_idx ON ai_usage_logs (created_at DESC);

CREATE TABLE IF NOT EXISTS autoclipper_jobs (
  id              TEXT PRIMARY KEY,
  job_type        TEXT NOT NULL
    CHECK (job_type IN ('campaign_run','source_ingest','clip_auto_edit','full_session_auto')),
  campaign_id     TEXT REFERENCES campaigns(id) ON DELETE CASCADE,
  session_id      TEXT REFERENCES sessions(id) ON DELETE SET NULL,
  source_id       TEXT REFERENCES campaign_sources(id) ON DELETE SET NULL,
  clip_id         TEXT REFERENCES clips(id) ON DELETE SET NULL,
  status          TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending','running','retry_wait','completed','failed','cancelled')),
  progress        REAL NOT NULL DEFAULT 0,
  current_step    TEXT NOT NULL DEFAULT 'queued',
  attempts        INTEGER NOT NULL DEFAULT 0,
  max_attempts    INTEGER NOT NULL DEFAULT 3,
  idempotency_key TEXT NOT NULL UNIQUE,
  payload_json    TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(payload_json)),
  result_json     TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(result_json)),
  last_error      TEXT,
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_jobs_status_idx ON autoclipper_jobs (status, created_at DESC);
CREATE INDEX IF NOT EXISTS ac_jobs_campaign_idx ON autoclipper_jobs (campaign_id, created_at DESC);

CREATE TABLE IF NOT EXISTS earnings_entries (
  id          TEXT PRIMARY KEY,
  campaign_id TEXT REFERENCES campaigns(id) ON DELETE SET NULL,
  clip_id     TEXT REFERENCES clips(id) ON DELETE SET NULL,
  platform    TEXT NOT NULL DEFAULT 'youtube'
    CHECK (platform IN ('youtube','tiktok','instagram','other')),
  source_type TEXT NOT NULL DEFAULT 'ad_revenue'
    CHECK (source_type IN ('ad_revenue','affiliate','sponsorship','bonus','other')),
  amount_usd  REAL NOT NULL DEFAULT 0,
  note        TEXT NOT NULL DEFAULT '',
  earned_at   TEXT NOT NULL,
  created_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ac_earnings_created_idx ON earnings_entries (earned_at DESC);
