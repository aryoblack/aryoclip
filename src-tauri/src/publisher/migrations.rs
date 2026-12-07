//! Additive, versioned SQLite migrations for the Social Publisher subsystem.
//! Compatible with AryoClip's existing Python SQLite schema (WAL mode, foreign_keys ON, UUIDv4, UTC ISO-8601).

use std::path::Path;

use rusqlite::{params, Connection};

use crate::publisher::{utc_now_iso, PublisherResult};

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "001_social_publisher_core",
    sql: r#"
CREATE TABLE IF NOT EXISTS social_accounts (
  id                  TEXT PRIMARY KEY,
  platform            TEXT NOT NULL CHECK (platform IN ('facebook', 'tiktok')),
  account_type        TEXT NOT NULL CHECK (account_type IN ('facebook_page', 'facebook_profile', 'tiktok_creator')),
  external_account_id TEXT NOT NULL,
  parent_account_id   TEXT REFERENCES social_accounts(id) ON DELETE SET NULL,
  display_name        TEXT NOT NULL,
  username            TEXT NOT NULL DEFAULT '',
  avatar_url          TEXT NOT NULL DEFAULT '',
  connection_status   TEXT NOT NULL DEFAULT 'connected'
    CHECK (connection_status IN ('connected', 'auth_required', 'expired', 'revoked', 'disabled', 'not_supported')),
  capability_state    TEXT NOT NULL DEFAULT 'ready'
    CHECK (capability_state IN ('ready', 'unaudited_private_only', 'disabled_pending_approval', 'not_supported')),
  capability_reason   TEXT NOT NULL DEFAULT '',
  granted_scopes      TEXT NOT NULL DEFAULT '',
  metadata_json       TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
  created_at          TEXT NOT NULL,
  updated_at          TEXT NOT NULL,
  UNIQUE (platform, account_type, external_account_id)
);
CREATE INDEX IF NOT EXISTS social_accounts_platform_idx ON social_accounts (platform, connection_status);

CREATE TABLE IF NOT EXISTS social_tokens_metadata (
  id                 TEXT PRIMARY KEY,
  account_id         TEXT NOT NULL UNIQUE REFERENCES social_accounts(id) ON DELETE CASCADE,
  vault_access_ref   TEXT NOT NULL UNIQUE,
  vault_refresh_ref  TEXT NOT NULL DEFAULT '',
  token_type         TEXT NOT NULL DEFAULT 'Bearer',
  scopes             TEXT NOT NULL DEFAULT '',
  access_expires_at  TEXT,
  refresh_expires_at TEXT,
  last_refreshed_at  TEXT,
  token_health       TEXT NOT NULL DEFAULT 'healthy'
    CHECK (token_health IN ('healthy', 'expiring_soon', 'expired', 'revoked', 'missing')),
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS social_tokens_health_idx ON social_tokens_metadata (token_health, access_expires_at);

CREATE TABLE IF NOT EXISTS publish_jobs (
  id              TEXT PRIMARY KEY,
  clip_id         TEXT,
  title           TEXT NOT NULL DEFAULT '',
  caption         TEXT NOT NULL DEFAULT '',
  hashtags_json   TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(hashtags_json)),
  video_path      TEXT NOT NULL,
  thumbnail_path  TEXT NOT NULL DEFAULT '',
  priority        INTEGER NOT NULL DEFAULT 0,
  scheduled_at    TEXT,
  timezone        TEXT NOT NULL DEFAULT 'UTC',
  catch_up_policy TEXT NOT NULL DEFAULT 'publish_immediately'
    CHECK (catch_up_policy IN ('publish_immediately', 'skip_if_missed', 'reschedule_next_slot')),
  overall_status  TEXT NOT NULL DEFAULT 'DRAFT'
    CHECK (overall_status IN (
      'DRAFT','SCHEDULED','QUEUED','PROCESSING','UPLOADING','PUBLISHING',
      'PUBLISHED','PARTIAL_SUCCESS','RETRY_WAIT','FAILED','PAUSED',
      'CANCELLED','AUTH_REQUIRED','NEEDS_USER_ACTION'
    )),
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS publish_jobs_status_sched_idx ON publish_jobs (overall_status, scheduled_at, priority DESC);

CREATE TABLE IF NOT EXISTS publish_targets (
  id                     TEXT PRIMARY KEY,
  job_id                 TEXT NOT NULL REFERENCES publish_jobs(id) ON DELETE CASCADE,
  account_id             TEXT NOT NULL REFERENCES social_accounts(id) ON DELETE CASCADE,
  platform               TEXT NOT NULL CHECK (platform IN ('facebook', 'tiktok')),
  target_type            TEXT NOT NULL
    CHECK (target_type IN ('facebook_page_feed', 'facebook_page_reel', 'facebook_personal_profile', 'tiktok_direct_post')),
  status                 TEXT NOT NULL DEFAULT 'DRAFT'
    CHECK (status IN (
      'DRAFT','SCHEDULED','QUEUED','PROCESSING','UPLOADING','PUBLISHING',
      'PUBLISHED','RETRY_WAIT','FAILED','PAUSED','CANCELLED','AUTH_REQUIRED','NEEDS_USER_ACTION'
    )),
  idempotency_key        TEXT NOT NULL UNIQUE,
  platform_options_json  TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(platform_options_json)),
  user_consent_confirmed INTEGER NOT NULL DEFAULT 0 CHECK (user_consent_confirmed IN (0,1)),
  is_aigc                INTEGER NOT NULL DEFAULT 0 CHECK (is_aigc IN (0,1)),
  attempts               INTEGER NOT NULL DEFAULT 0,
  max_attempts           INTEGER NOT NULL DEFAULT 5,
  next_retry_at          TEXT,
  lease_owner            TEXT,
  lease_expires_at       TEXT,
  provider_publish_id    TEXT,
  provider_post_id       TEXT,
  provider_post_url      TEXT,
  provider_request_id    TEXT,
  error_code             TEXT,
  error_category         TEXT
    CHECK (error_category IS NULL OR error_category IN ('retryable','permanent','authorization','rate_limit','user_action_required')),
  last_error             TEXT,
  published_at           TEXT,
  created_at             TEXT NOT NULL,
  updated_at             TEXT NOT NULL,
  UNIQUE (job_id, account_id, target_type)
);
CREATE INDEX IF NOT EXISTS publish_targets_claim_idx ON publish_targets (status, next_retry_at, lease_expires_at);
CREATE INDEX IF NOT EXISTS publish_targets_job_idx ON publish_targets (job_id, status);

CREATE TABLE IF NOT EXISTS publish_logs (
  id                  TEXT PRIMARY KEY,
  job_id              TEXT REFERENCES publish_jobs(id) ON DELETE CASCADE,
  target_id           TEXT REFERENCES publish_targets(id) ON DELETE CASCADE,
  level               TEXT NOT NULL DEFAULT 'info' CHECK (level IN ('debug','info','warning','error')),
  event_type          TEXT NOT NULL,
  message             TEXT NOT NULL,
  http_status         INTEGER,
  provider_request_id TEXT,
  created_at          TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS publish_logs_job_idx ON publish_logs (job_id, created_at);
CREATE INDEX IF NOT EXISTS publish_logs_target_idx ON publish_logs (target_id, created_at);

CREATE TABLE IF NOT EXISTS publisher_settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL CHECK (json_valid(value_json)),
  updated_at TEXT NOT NULL
);
"#,
}];

/// Opens a SQLite connection configured for safe concurrent access alongside Python `backend/db.py`.
pub fn open_db(db_path: &Path) -> PublisherResult<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    configure_connection(&conn)?;
    Ok(conn)
}

pub fn configure_connection(conn: &Connection) -> PublisherResult<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 30000;
         PRAGMA synchronous = NORMAL;",
    )?;
    Ok(())
}

/// Runs all pending additive migrations inside per-migration transactions.
pub fn run_migrations(conn: &mut Connection) -> PublisherResult<Vec<i64>> {
    configure_connection(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS publisher_schema_migrations (
            version    INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;

    let mut applied = Vec::new();
    for m in MIGRATIONS {
        let already: Option<i64> = conn
            .query_row(
                "SELECT version FROM publisher_schema_migrations WHERE version = ?1",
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
            "INSERT INTO publisher_schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![m.version, m.name, utc_now_iso()],
        )?;
        tx.commit()?;
        applied.push(m.version);
    }
    Ok(applied)
}

/// Seeds default publisher settings if not already present.
pub fn seed_default_settings(conn: &Connection) -> PublisherResult<()> {
    let now = utc_now_iso();
    let defaults = [
        ("graph_api_version", "\"v22.0\""),
        ("worker_concurrency", "2"),
        ("startup_opt_in", "false"),
        ("default_catch_up_policy", "\"publish_immediately\""),
        ("missed_schedule_grace_minutes", "60"),
        ("oauth_broker_url", "\"\""),
        ("oauth_callback_port", "38451"),
        ("tiktok_audit_status", "\"unaudited_private_only\""),
    ];
    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO publisher_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
            params![k, v, now],
        )?;
    }
    Ok(())
}
