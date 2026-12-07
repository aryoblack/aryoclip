use aryoclip_lib::publisher::audit_logger::{redact_secrets, write_log};
use aryoclip_lib::publisher::credential_vault::{CredentialVault, InMemoryVault};
use aryoclip_lib::publisher::migrations::{open_db, run_migrations, seed_default_settings};
use tempfile::NamedTempFile;

#[test]
fn additive_migrations_preserve_existing_aryoclip_tables_and_data() {
    let tmp = NamedTempFile::new().expect("temp db");
    let mut conn = open_db(tmp.path()).expect("open db");

    // Simulate existing AryoClip Python schema & row
    conn.execute_batch(
        r#"
        CREATE TABLE sessions (
            id TEXT PRIMARY KEY,
            source_type TEXT NOT NULL,
            source_url TEXT,
            source_path TEXT,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            transcribe_mode TEXT NOT NULL,
            output_dir TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE clips (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            rank INTEGER NOT NULL,
            start_s REAL NOT NULL,
            end_s REAL NOT NULL,
            score_total INTEGER NOT NULL,
            score_hook INTEGER NOT NULL,
            score_flow INTEGER NOT NULL,
            score_value INTEGER NOT NULL,
            hook_title TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        INSERT INTO sessions (id, source_type, source_url, provider, model, transcribe_mode, output_dir, created_at, updated_at)
        VALUES ('sess-1', 'url', 'https://example.com/v', 'groq', 'gpt', 'online', 'C:/out', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
        INSERT INTO clips (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, hook_title, created_at, updated_at)
        VALUES ('clip-1', 'sess-1', 1, 0.0, 30.0, 90, 90, 90, 90, 'Test Hook', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
        "#,
    )
    .expect("seed legacy schema");

    let applied1 = run_migrations(&mut conn).expect("run migrations 1");
    assert_eq!(applied1, vec![1]);

    // Idempotent second run
    let applied2 = run_migrations(&mut conn).expect("run migrations 2");
    assert!(applied2.is_empty());

    seed_default_settings(&conn).expect("seed settings");

    // Existing clip data intact
    let hook: String = conn
        .query_row("SELECT hook_title FROM clips WHERE id='clip-1'", [], |r| r.get(0))
        .expect("existing clip intact");
    assert_eq!(hook, "Test Hook");

    // Verify WAL mode and foreign_keys ON
    let journal: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .expect("pragma journal_mode");
    assert_eq!(journal.to_lowercase(), "wal");

    let fk: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .expect("pragma foreign_keys");
    assert_eq!(fk, 1);

    // Insert social account + token metadata (no plaintext tokens) + job + target + log
    conn.execute(
        "INSERT INTO social_accounts (id, platform, account_type, external_account_id, display_name, created_at, updated_at)
         VALUES ('acc-1', 'tiktok', 'tiktok_creator', 'tt-123', 'Creator One', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("insert account");

    conn.execute(
        "INSERT INTO social_tokens_metadata (id, account_id, vault_access_ref, vault_refresh_ref, created_at, updated_at)
         VALUES ('tok-1', 'acc-1', 'aryoclip:acc-1:access', 'aryoclip:acc-1:refresh', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("insert token metadata");

    conn.execute(
        "INSERT INTO publish_jobs (id, clip_id, title, video_path, overall_status, created_at, updated_at)
         VALUES ('job-1', 'clip-1', 'My Clip', 'C:/out/clip.mp4', 'QUEUED', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("insert job");

    conn.execute(
        "INSERT INTO publish_targets (id, job_id, account_id, platform, target_type, status, idempotency_key, created_at, updated_at)
         VALUES ('tgt-1', 'job-1', 'acc-1', 'tiktok', 'tiktok_direct_post', 'QUEUED', 'job-1:acc-1:tiktok_direct_post', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    )
    .expect("insert target");

    write_log(
        &conn,
        Some("job-1"),
        Some("tgt-1"),
        "info",
        "created",
        "Authorization: Bearer super_secret_token_123456",
        None,
        None,
    )
    .expect("write log");

    let logged_msg: String = conn
        .query_row("SELECT message FROM publish_logs WHERE target_id='tgt-1'", [], |r| r.get(0))
        .expect("read log");
    assert!(!logged_msg.contains("super_secret_token_123456"));
    assert!(logged_msg.contains("[REDACTED]"));

    // Verify invalid status is rejected by CHECK constraint
    let bad_status = conn.execute(
        "INSERT INTO publish_targets (id, job_id, account_id, platform, target_type, status, idempotency_key, created_at, updated_at)
         VALUES ('tgt-bad', 'job-1', 'acc-1', 'tiktok', 'tiktok_direct_post', 'BOGUS', 'k2', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        [],
    );
    assert!(bad_status.is_err());
}

#[test]
fn vault_and_redactor_protect_tokens() {
    let vault = InMemoryVault::new();
    vault.set_secret("acc-1:access", "act.secret_tiktok_token_value").unwrap();
    assert_eq!(
        vault.get_secret("acc-1:access").unwrap().as_deref(),
        Some("act.secret_tiktok_token_value")
    );
    vault.delete_secret("acc-1:access").unwrap();
    assert!(vault.get_secret("acc-1:access").unwrap().is_none());

    let raw = "POST https://graph.facebook.com?access_token=EAA1234567890abcdef&client_secret=mysecretvalue";
    let safe = redact_secrets(raw);
    assert!(!safe.contains("EAA1234567890abcdef"));
    assert!(!safe.contains("mysecretvalue"));
}
