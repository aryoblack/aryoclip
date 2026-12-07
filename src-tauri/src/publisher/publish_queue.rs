//! Persistent SQLite publish queue with atomic target claiming, leases, and partial-success tracking.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::publisher::audit_logger::write_log;
use crate::publisher::provider_traits::TargetType;
use crate::publisher::{utc_now_iso, PublisherError, PublisherResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTargetInput {
    pub account_id: String,
    pub target_type: TargetType,
    pub platform_options: serde_json::Value,
    pub user_consent_confirmed: bool,
    pub is_aigc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePublishJobInput {
    pub clip_id: Option<String>,
    pub title: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub video_path: String,
    pub thumbnail_path: Option<String>,
    pub priority: i32,
    pub scheduled_at: Option<String>,
    pub timezone: String,
    pub catch_up_policy: String,
    pub save_as_draft: bool,
    pub targets: Vec<CreateTargetInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishTargetRecord {
    pub id: String,
    pub job_id: String,
    pub account_id: String,
    pub account_name: String,
    pub platform: String,
    pub target_type: String,
    pub status: String,
    pub idempotency_key: String,
    pub platform_options_json: String,
    pub user_consent_confirmed: bool,
    pub is_aigc: bool,
    pub attempts: u32,
    pub max_attempts: u32,
    pub next_retry_at: Option<String>,
    pub provider_publish_id: Option<String>,
    pub provider_post_id: Option<String>,
    pub provider_post_url: Option<String>,
    pub provider_request_id: Option<String>,
    pub error_code: Option<String>,
    pub error_category: Option<String>,
    pub last_error: Option<String>,
    pub published_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishJobWithTargets {
    pub id: String,
    pub clip_id: Option<String>,
    pub title: String,
    pub caption: String,
    pub hashtags_json: String,
    pub video_path: String,
    pub priority: i32,
    pub scheduled_at: Option<String>,
    pub timezone: String,
    pub catch_up_policy: String,
    pub overall_status: String,
    pub created_at: String,
    pub updated_at: String,
    pub targets: Vec<PublishTargetRecord>,
}

#[derive(Debug, Clone)]
pub struct ClaimedTarget {
    pub target_id: String,
    pub job_id: String,
    pub account_id: String,
    pub external_account_id: String,
    pub platform: String,
    pub target_type: String,
    pub title: String,
    pub caption: String,
    pub hashtags_json: String,
    pub video_path: String,
    pub platform_options_json: String,
    pub user_consent_confirmed: bool,
    pub is_aigc: bool,
    pub idempotency_key: String,
    pub attempts: u32,
    pub max_attempts: u32,
    pub provider_publish_id: Option<String>,
}

pub fn create_publish_job(
    conn: &mut Connection,
    input: CreatePublishJobInput,
) -> PublisherResult<PublishJobWithTargets> {
    if input.targets.is_empty() {
        return Err(PublisherError::Validation(
            "at least one publish target is required".into(),
        ));
    }

    let now = utc_now_iso();
    let job_id = uuid::Uuid::new_v4().to_string();
    let initial_status = if input.save_as_draft {
        "DRAFT"
    } else if input.scheduled_at.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        "SCHEDULED"
    } else {
        "QUEUED"
    };

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO publish_jobs (
            id, clip_id, title, caption, hashtags_json, video_path, thumbnail_path,
            priority, scheduled_at, timezone, catch_up_policy, overall_status, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            job_id,
            input.clip_id,
            input.title,
            input.caption,
            serde_json::to_string(&input.hashtags)?,
            input.video_path,
            input.thumbnail_path.unwrap_or_default(),
            input.priority,
            input.scheduled_at,
            input.timezone,
            input.catch_up_policy,
            initial_status,
            now,
            now,
        ],
    )?;

    for t in &input.targets {
        let (platform, account_type, cap_state): (String, String, String) = tx
            .query_row(
                "SELECT platform, account_type, capability_state FROM social_accounts WHERE id = ?1",
                params![t.account_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| PublisherError::NotFound(format!("account {} not found", t.account_id)))?;

        if t.target_type == TargetType::FacebookPersonalProfile || account_type == "facebook_profile" {
            return Err(PublisherError::Unsupported(
                "Facebook personal profile publishing is NOT_SUPPORTED by official Meta Graph API.".into(),
            ));
        }
        if cap_state == "disabled_pending_approval" || cap_state == "not_supported" {
            return Err(PublisherError::Unsupported(format!(
                "Target account {} is in capability state '{cap_state}'",
                t.account_id
            )));
        }

        let target_id = uuid::Uuid::new_v4().to_string();
        let idem_key = format!("{}:{}:{}", job_id, t.account_id, t.target_type.as_str());
        tx.execute(
            "INSERT INTO publish_targets (
                id, job_id, account_id, platform, target_type, status, idempotency_key,
                platform_options_json, user_consent_confirmed, is_aigc, attempts, max_attempts,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 5, ?11, ?12)",
            params![
                target_id,
                job_id,
                t.account_id,
                platform,
                t.target_type.as_str(),
                initial_status,
                idem_key,
                serde_json::to_string(&t.platform_options)?,
                if t.user_consent_confirmed { 1 } else { 0 },
                if t.is_aigc { 1 } else { 0 },
                now,
                now,
            ],
        )?;

        write_log(
            &tx,
            Some(&job_id),
            Some(&target_id),
            "info",
            "target_created",
            &format!("Target queued ({}) with status {initial_status}", t.target_type.as_str()),
            None,
            None,
        )?;
    }

    tx.commit()?;
    get_job_with_targets(conn, &job_id)?
        .ok_or_else(|| PublisherError::NotFound("job missing after insert".into()))
}

/// Atomically claims due targets using a `BEGIN IMMEDIATE` transaction with lease expiry & missed-schedule handling.
pub fn claim_next_due_targets(
    conn: &mut Connection,
    worker_id: &str,
    limit: usize,
    lease_secs: i64,
    missed_grace_minutes: i64,
) -> PublisherResult<Vec<ClaimedTarget>> {
    let now_dt = Utc::now();
    let now = now_dt.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let lease_until = (now_dt + Duration::seconds(lease_secs))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

    // 1. Recover expired leases from crashed workers
    let recovered = tx.execute(
        "UPDATE publish_targets
         SET status = 'RETRY_WAIT', lease_owner = NULL, lease_expires_at = NULL, updated_at = ?1
         WHERE status IN ('PROCESSING', 'UPLOADING', 'PUBLISHING')
           AND lease_expires_at IS NOT NULL
           AND lease_expires_at <= ?1",
        params![now],
    )?;
    if recovered > 0 {
        write_log(
            &tx,
            None,
            None,
            "warning",
            "lease_recovered",
            &format!("Recovered {recovered} expired worker lease(s) after crash/timeout"),
            None,
            None,
        )?;
    }

    // 2. Promote due SCHEDULED targets respecting missed-schedule catch_up_policy
    let mut sched_stmt = tx.prepare(
        "SELECT pt.id, pj.id, pj.scheduled_at, pj.catch_up_policy
         FROM publish_targets pt
         JOIN publish_jobs pj ON pj.id = pt.job_id
         WHERE pt.status = 'SCHEDULED'
           AND pj.overall_status NOT IN ('PAUSED', 'CANCELLED', 'DRAFT')
           AND pj.scheduled_at IS NOT NULL
           AND pj.scheduled_at <= ?1",
    )?;
    let due_sched: Vec<(String, String, String, String)> = sched_stmt
        .query_map(params![now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(sched_stmt);

    for (tid, jid, sched_at, policy) in due_sched {
        let is_missed = DateTime::parse_from_rfc3339(&sched_at)
            .map(|dt| now_dt - dt.with_timezone(&Utc) > Duration::minutes(missed_grace_minutes))
            .unwrap_or(false);
        if is_missed && policy == "skip_if_missed" {
            tx.execute(
                "UPDATE publish_targets SET status = 'CANCELLED', last_error = 'Skipped due to missed schedule policy', updated_at = ?1 WHERE id = ?2",
                params![now, tid],
            )?;
            write_log(
                &tx,
                Some(&jid),
                Some(&tid),
                "warning",
                "schedule_skipped",
                "Scheduled publish missed grace window and was skipped per catch_up_policy",
                None,
                None,
            )?;
        } else if is_missed && policy == "reschedule_next_slot" {
            let next_slot = (now_dt + Duration::minutes(15))
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string();
            tx.execute(
                "UPDATE publish_jobs SET scheduled_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![next_slot, now, jid],
            )?;
        } else {
            tx.execute(
                "UPDATE publish_targets SET status = 'QUEUED', updated_at = ?1 WHERE id = ?2",
                params![now, tid],
            )?;
        }
    }

    // 3. Select and claim up to `limit` due QUEUED / RETRY_WAIT targets
    let mut stmt = tx.prepare(
        "SELECT pt.id, pt.job_id, pt.account_id, sa.external_account_id, pt.platform,
                pt.target_type, pj.title, pj.caption, pj.hashtags_json, pj.video_path,
                pt.platform_options_json, pt.user_consent_confirmed, pt.is_aigc,
                pt.idempotency_key, pt.attempts, pt.max_attempts, pt.provider_publish_id
         FROM publish_targets pt
         JOIN publish_jobs pj ON pj.id = pt.job_id
         JOIN social_accounts sa ON sa.id = pt.account_id
         WHERE pt.status IN ('QUEUED', 'RETRY_WAIT')
           AND (pt.next_retry_at IS NULL OR pt.next_retry_at <= ?1)
           AND pj.overall_status NOT IN ('PAUSED', 'CANCELLED', 'DRAFT')
           AND sa.connection_status = 'connected'
         ORDER BY pj.priority DESC, pt.created_at ASC
         LIMIT ?2",
    )?;

    let candidates: Vec<ClaimedTarget> = stmt
        .query_map(params![now, limit as i64], |r| {
            Ok(ClaimedTarget {
                target_id: r.get(0)?,
                job_id: r.get(1)?,
                account_id: r.get(2)?,
                external_account_id: r.get(3)?,
                platform: r.get(4)?,
                target_type: r.get(5)?,
                title: r.get(6)?,
                caption: r.get(7)?,
                hashtags_json: r.get(8)?,
                video_path: r.get(9)?,
                platform_options_json: r.get(10)?,
                user_consent_confirmed: r.get::<_, i64>(11)? == 1,
                is_aigc: r.get::<_, i64>(12)? == 1,
                idempotency_key: r.get(13)?,
                attempts: r.get::<_, u32>(14)?,
                max_attempts: r.get::<_, u32>(15)?,
                provider_publish_id: r.get(16)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for c in &candidates {
        tx.execute(
            "UPDATE publish_targets
             SET status = 'PROCESSING', attempts = attempts + 1, lease_owner = ?1,
                 lease_expires_at = ?2, updated_at = ?3
             WHERE id = ?4",
            params![worker_id, lease_until, now, c.target_id],
        )?;
        tx.execute(
            "UPDATE publish_jobs SET overall_status = 'PROCESSING', updated_at = ?1 WHERE id = ?2 AND overall_status IN ('QUEUED', 'SCHEDULED')",
            params![now, c.job_id],
        )?;
    }

    tx.commit()?;
    Ok(candidates)
}

/// Recomputes `publish_jobs.overall_status` from its per-target statuses without erasing successful targets.
pub fn recompute_job_overall_status(conn: &Connection, job_id: &str) -> PublisherResult<String> {
    let mut stmt = conn.prepare("SELECT status FROM publish_targets WHERE job_id = ?1")?;
    let statuses: Vec<String> = stmt
        .query_map(params![job_id], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;

    if statuses.is_empty() {
        return Ok("DRAFT".to_string());
    }

    let any_active = statuses.iter().any(|s| {
        matches!(
            s.as_str(),
            "PROCESSING" | "UPLOADING" | "PUBLISHING" | "QUEUED" | "RETRY_WAIT"
        )
    });
    let published_cnt = statuses.iter().filter(|s| s.as_str() == "PUBLISHED").count();
    let failed_cnt = statuses
        .iter()
        .filter(|s| matches!(s.as_str(), "FAILED" | "AUTH_REQUIRED" | "NEEDS_USER_ACTION"))
        .count();

    let overall = if published_cnt == statuses.len() {
        "PUBLISHED"
    } else if any_active {
        if statuses.iter().any(|s| s == "UPLOADING") {
            "UPLOADING"
        } else if statuses.iter().any(|s| s == "PUBLISHING") {
            "PUBLISHING"
        } else if statuses.iter().any(|s| s == "PROCESSING") {
            "PROCESSING"
        } else if statuses.iter().any(|s| s == "RETRY_WAIT") {
            "RETRY_WAIT"
        } else {
            "QUEUED"
        }
    } else if published_cnt > 0 && failed_cnt > 0 {
        "PARTIAL_SUCCESS"
    } else if statuses.iter().any(|s| s == "AUTH_REQUIRED") {
        "AUTH_REQUIRED"
    } else if statuses.iter().any(|s| s == "NEEDS_USER_ACTION") {
        "NEEDS_USER_ACTION"
    } else if failed_cnt > 0 {
        "FAILED"
    } else if statuses.iter().all(|s| s == "CANCELLED") {
        "CANCELLED"
    } else if statuses.iter().all(|s| s == "PAUSED") {
        "PAUSED"
    } else if statuses.iter().all(|s| s == "SCHEDULED") {
        "SCHEDULED"
    } else {
        "DRAFT"
    };

    conn.execute(
        "UPDATE publish_jobs SET overall_status = ?1, updated_at = ?2 WHERE id = ?3",
        params![overall, utc_now_iso(), job_id],
    )?;
    Ok(overall.to_string())
}

pub fn set_target_action(conn: &Connection, target_id: &str, action: &str) -> PublisherResult<()> {
    let now = utc_now_iso();
    let job_id: String = conn
        .query_row(
            "SELECT job_id FROM publish_targets WHERE id = ?1",
            params![target_id],
            |r| r.get(0),
        )
        .map_err(|_| PublisherError::NotFound(format!("target {target_id} not found")))?;

    match action {
        "pause" => {
            conn.execute(
                "UPDATE publish_targets SET status = 'PAUSED', lease_owner = NULL, lease_expires_at = NULL, updated_at = ?1 WHERE id = ?2 AND status != 'PUBLISHED'",
                params![now, target_id],
            )?;
        }
        "cancel" => {
            conn.execute(
                "UPDATE publish_targets SET status = 'CANCELLED', lease_owner = NULL, lease_expires_at = NULL, updated_at = ?1 WHERE id = ?2 AND status != 'PUBLISHED'",
                params![now, target_id],
            )?;
        }
        "retry" | "resume" => {
            conn.execute(
                "UPDATE publish_targets SET status = 'QUEUED', next_retry_at = NULL, last_error = NULL, error_code = NULL, error_category = NULL, lease_owner = NULL, lease_expires_at = NULL, updated_at = ?1 WHERE id = ?2 AND status != 'PUBLISHED'",
                params![now, target_id],
            )?;
            conn.execute(
                "UPDATE publish_jobs SET overall_status = 'QUEUED', updated_at = ?1 WHERE id = ?2 AND overall_status IN ('PAUSED', 'FAILED', 'PARTIAL_SUCCESS', 'AUTH_REQUIRED', 'NEEDS_USER_ACTION')",
                params![now, job_id],
            )?;
        }
        _ => return Err(PublisherError::Validation(format!("unknown target action: {action}"))),
    }

    write_log(
        conn,
        Some(&job_id),
        Some(target_id),
        "info",
        "target_action",
        &format!("User triggered '{action}' on target"),
        None,
        None,
    )?;
    recompute_job_overall_status(conn, &job_id)?;
    Ok(())
}

pub fn get_job_with_targets(conn: &Connection, job_id: &str) -> PublisherResult<Option<PublishJobWithTargets>> {
    let all = list_jobs_with_targets(conn, 200)?;
    Ok(all.into_iter().find(|j| j.id == job_id))
}

pub fn list_jobs_with_targets(conn: &Connection, limit: usize) -> PublisherResult<Vec<PublishJobWithTargets>> {
    let mut job_stmt = conn.prepare(
        "SELECT id, clip_id, title, caption, hashtags_json, video_path, priority,
                scheduled_at, timezone, catch_up_policy, overall_status, created_at, updated_at
         FROM publish_jobs
         ORDER BY created_at DESC
         LIMIT ?1",
    )?;
    let mut jobs: Vec<PublishJobWithTargets> = job_stmt
        .query_map(params![limit as i64], |r| {
            Ok(PublishJobWithTargets {
                id: r.get(0)?,
                clip_id: r.get(1)?,
                title: r.get(2)?,
                caption: r.get(3)?,
                hashtags_json: r.get(4)?,
                video_path: r.get(5)?,
                priority: r.get(6)?,
                scheduled_at: r.get(7)?,
                timezone: r.get(8)?,
                catch_up_policy: r.get(9)?,
                overall_status: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
                targets: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut tgt_stmt = conn.prepare(
        "SELECT pt.id, pt.job_id, pt.account_id, COALESCE(sa.display_name, ''), pt.platform,
                pt.target_type, pt.status, pt.idempotency_key, pt.platform_options_json,
                pt.user_consent_confirmed, pt.is_aigc, pt.attempts, pt.max_attempts,
                pt.next_retry_at, pt.provider_publish_id, pt.provider_post_id,
                pt.provider_post_url, pt.provider_request_id, pt.error_code,
                pt.error_category, pt.last_error, pt.published_at, pt.created_at, pt.updated_at
         FROM publish_targets pt
         LEFT JOIN social_accounts sa ON sa.id = pt.account_id
         WHERE pt.job_id = ?1
         ORDER BY pt.created_at ASC",
    )?;

    for job in &mut jobs {
        job.targets = tgt_stmt
            .query_map(params![job.id], |r| {
                Ok(PublishTargetRecord {
                    id: r.get(0)?,
                    job_id: r.get(1)?,
                    account_id: r.get(2)?,
                    account_name: r.get(3)?,
                    platform: r.get(4)?,
                    target_type: r.get(5)?,
                    status: r.get(6)?,
                    idempotency_key: r.get(7)?,
                    platform_options_json: r.get(8)?,
                    user_consent_confirmed: r.get::<_, i64>(9)? == 1,
                    is_aigc: r.get::<_, i64>(10)? == 1,
                    attempts: r.get(11)?,
                    max_attempts: r.get(12)?,
                    next_retry_at: r.get(13)?,
                    provider_publish_id: r.get(14)?,
                    provider_post_id: r.get(15)?,
                    provider_post_url: r.get(16)?,
                    provider_request_id: r.get(17)?,
                    error_code: r.get(18)?,
                    error_category: r.get(19)?,
                    last_error: r.get(20)?,
                    published_at: r.get(21)?,
                    created_at: r.get(22)?,
                    updated_at: r.get(23)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
    }

    Ok(jobs)
}
