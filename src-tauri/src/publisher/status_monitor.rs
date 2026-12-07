//! Status monitoring, overview KPIs, and secret-free log retrieval.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::publisher::PublisherResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublisherOverview {
    pub connected_accounts: i64,
    pub scheduled_targets: i64,
    pub queued_or_active_targets: i64,
    pub published_targets: i64,
    pub failed_or_attention_targets: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishLogEntry {
    pub id: String,
    pub job_id: Option<String>,
    pub target_id: Option<String>,
    pub level: String,
    pub event_type: String,
    pub message: String,
    pub http_status: Option<i64>,
    pub provider_request_id: Option<String>,
    pub created_at: String,
}

pub fn get_overview(conn: &Connection) -> PublisherResult<PublisherOverview> {
    let connected_accounts: i64 = conn.query_row(
        "SELECT COUNT(*) FROM social_accounts WHERE connection_status = 'connected' AND capability_state != 'not_supported'",
        [],
        |r| r.get(0),
    )?;
    let scheduled_targets: i64 = conn.query_row(
        "SELECT COUNT(*) FROM publish_targets WHERE status = 'SCHEDULED'",
        [],
        |r| r.get(0),
    )?;
    let queued_or_active_targets: i64 = conn.query_row(
        "SELECT COUNT(*) FROM publish_targets WHERE status IN ('QUEUED','PROCESSING','UPLOADING','PUBLISHING','RETRY_WAIT')",
        [],
        |r| r.get(0),
    )?;
    let published_targets: i64 = conn.query_row(
        "SELECT COUNT(*) FROM publish_targets WHERE status = 'PUBLISHED'",
        [],
        |r| r.get(0),
    )?;
    let failed_or_attention_targets: i64 = conn.query_row(
        "SELECT COUNT(*) FROM publish_targets WHERE status IN ('FAILED','AUTH_REQUIRED','NEEDS_USER_ACTION')",
        [],
        |r| r.get(0),
    )?;

    Ok(PublisherOverview {
        connected_accounts,
        scheduled_targets,
        queued_or_active_targets,
        published_targets,
        failed_or_attention_targets,
    })
}

pub fn list_logs(
    conn: &Connection,
    job_id: Option<&str>,
    target_id: Option<&str>,
    limit: usize,
) -> PublisherResult<Vec<PublishLogEntry>> {
    let sql = match (job_id, target_id) {
        (_, Some(_)) => {
            "SELECT id, job_id, target_id, level, event_type, message, http_status, provider_request_id, created_at
             FROM publish_logs WHERE target_id = ?1 ORDER BY created_at DESC LIMIT ?2"
        }
        (Some(_), None) => {
            "SELECT id, job_id, target_id, level, event_type, message, http_status, provider_request_id, created_at
             FROM publish_logs WHERE job_id = ?1 ORDER BY created_at DESC LIMIT ?2"
        }
        (None, None) => {
            "SELECT id, job_id, target_id, level, event_type, message, http_status, provider_request_id, created_at
             FROM publish_logs ORDER BY created_at DESC LIMIT ?1"
        }
    };

    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<PublishLogEntry> {
        Ok(PublishLogEntry {
            id: r.get(0)?,
            job_id: r.get(1)?,
            target_id: r.get(2)?,
            level: r.get(3)?,
            event_type: r.get(4)?,
            message: r.get(5)?,
            http_status: r.get(6)?,
            provider_request_id: r.get(7)?,
            created_at: r.get(8)?,
        })
    };

    let rows = if let Some(tid) = target_id {
        stmt.query_map(params![tid, limit as i64], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    } else if let Some(jid) = job_id {
        stmt.query_map(params![jid, limit as i64], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        stmt.query_map(params![limit as i64], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    };

    Ok(rows)
}
