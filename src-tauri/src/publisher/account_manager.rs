//! Multi-account management for connected Facebook and TikTok accounts.
//! Enforces strict per-account token isolation in CredentialVault (no shared tokens across accounts).

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::publisher::audit_logger::write_log;
use crate::publisher::credential_vault::CredentialVault;
use crate::publisher::provider_traits::{AccountType, CapabilityState, ProviderPlatform, TokenBundle};
use crate::publisher::{utc_now_iso, PublisherError, PublisherResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialAccountSummary {
    pub id: String,
    pub platform: String,
    pub account_type: String,
    pub external_account_id: String,
    pub parent_account_id: Option<String>,
    pub display_name: String,
    pub username: String,
    pub avatar_url: String,
    pub connection_status: String,
    pub capability_state: String,
    pub capability_reason: String,
    pub granted_scopes: String,
    pub token_health: String,
    pub access_expires_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertAccountInput {
    pub platform: ProviderPlatform,
    pub account_type: AccountType,
    pub external_account_id: String,
    pub parent_account_id: Option<String>,
    pub display_name: String,
    pub username: String,
    pub avatar_url: String,
    pub connection_status: String,
    pub capability_state: CapabilityState,
    pub capability_reason: String,
    pub metadata_json: String,
}

pub fn access_vault_ref(account_id: &str) -> String {
    format!("aryoclip:acct:{account_id}:access")
}

pub fn refresh_vault_ref(account_id: &str) -> String {
    format!("aryoclip:acct:{account_id}:refresh")
}

/// Inserts or updates a social account and its isolated CredentialVault token references.
pub fn upsert_connected_account(
    conn: &mut Connection,
    vault: &dyn CredentialVault,
    input: UpsertAccountInput,
    tokens: Option<&TokenBundle>,
) -> PublisherResult<SocialAccountSummary> {
    let now = utc_now_iso();
    let existing_id: Option<String> = conn
        .query_row(
            "SELECT id FROM social_accounts WHERE platform = ?1 AND account_type = ?2 AND external_account_id = ?3",
            params![
                input.platform.as_str(),
                input.account_type.as_str(),
                input.external_account_id
            ],
            |r| r.get(0),
        )
        .ok();

    let account_id = existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let scopes_str = tokens
        .map(|t| t.scopes.join(","))
        .unwrap_or_default();

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO social_accounts (
            id, platform, account_type, external_account_id, parent_account_id,
            display_name, username, avatar_url, connection_status, capability_state,
            capability_reason, granted_scopes, metadata_json, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(platform, account_type, external_account_id) DO UPDATE SET
            parent_account_id = COALESCE(excluded.parent_account_id, social_accounts.parent_account_id),
            display_name = excluded.display_name,
            username = excluded.username,
            avatar_url = excluded.avatar_url,
            connection_status = excluded.connection_status,
            capability_state = excluded.capability_state,
            capability_reason = excluded.capability_reason,
            granted_scopes = CASE WHEN excluded.granted_scopes != '' THEN excluded.granted_scopes ELSE social_accounts.granted_scopes END,
            metadata_json = excluded.metadata_json,
            updated_at = excluded.updated_at",
        params![
            account_id,
            input.platform.as_str(),
            input.account_type.as_str(),
            input.external_account_id,
            input.parent_account_id,
            input.display_name,
            input.username,
            input.avatar_url,
            input.connection_status,
            input.capability_state.as_str(),
            input.capability_reason,
            scopes_str,
            input.metadata_json,
            now,
            now,
        ],
    )?;

    if let Some(tok) = tokens {
        let acc_ref = access_vault_ref(&account_id);
        let ref_ref = if tok.refresh_token.is_some() {
            refresh_vault_ref(&account_id)
        } else {
            String::new()
        };
        vault.set_secret(&acc_ref, &tok.access_token)?;
        if let Some(rt) = &tok.refresh_token {
            vault.set_secret(&ref_ref, rt)?;
        }

        let tok_id = uuid::Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO social_tokens_metadata (
                id, account_id, vault_access_ref, vault_refresh_ref, token_type,
                scopes, access_expires_at, refresh_expires_at, last_refreshed_at,
                token_health, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'healthy', ?10, ?11)
             ON CONFLICT(account_id) DO UPDATE SET
                vault_access_ref = excluded.vault_access_ref,
                vault_refresh_ref = CASE WHEN excluded.vault_refresh_ref != '' THEN excluded.vault_refresh_ref ELSE social_tokens_metadata.vault_refresh_ref END,
                token_type = excluded.token_type,
                scopes = excluded.scopes,
                access_expires_at = excluded.access_expires_at,
                refresh_expires_at = COALESCE(excluded.refresh_expires_at, social_tokens_metadata.refresh_expires_at),
                last_refreshed_at = excluded.last_refreshed_at,
                token_health = 'healthy',
                updated_at = excluded.updated_at",
            params![
                tok_id,
                account_id,
                acc_ref,
                ref_ref,
                tok.token_type,
                scopes_str,
                tok.access_expires_at,
                tok.refresh_expires_at,
                now,
                now,
                now,
            ],
        )?;
    }

    write_log(
        &tx,
        None,
        None,
        "info",
        "account_connected",
        &format!(
            "Account connected/updated: {} ({})",
            input.display_name,
            input.account_type.as_str()
        ),
        None,
        None,
    )?;
    tx.commit()?;

    get_account(conn, vault, &account_id)?
        .ok_or_else(|| PublisherError::NotFound("account missing after upsert".into()))
}

pub fn compute_token_health(
    has_secret: bool,
    stored_health: Option<&str>,
    expires_at: Option<&str>,
) -> String {
    if stored_health == Some("revoked") {
        return "revoked".to_string();
    }
    if !has_secret {
        return "missing".to_string();
    }
    if let Some(exp) = expires_at {
        if let Ok(dt) = DateTime::parse_from_rfc3339(exp) {
            let now = Utc::now();
            let exp_utc = dt.with_timezone(&Utc);
            if exp_utc <= now {
                return "expired".to_string();
            }
            if exp_utc <= now + Duration::hours(24) {
                return "expiring_soon".to_string();
            }
        }
    }
    stored_health.unwrap_or("healthy").to_string()
}

pub fn list_accounts(conn: &Connection, vault: &dyn CredentialVault) -> PublisherResult<Vec<SocialAccountSummary>> {
    let mut stmt = conn.prepare(
        "SELECT sa.id, sa.platform, sa.account_type, sa.external_account_id, sa.parent_account_id,
                sa.display_name, sa.username, sa.avatar_url, sa.connection_status,
                sa.capability_state, sa.capability_reason, sa.granted_scopes,
                stm.vault_access_ref, stm.token_health, stm.access_expires_at,
                sa.created_at, sa.updated_at
         FROM social_accounts sa
         LEFT JOIN social_tokens_metadata stm ON stm.account_id = sa.id
         ORDER BY sa.created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, String>(9)?,
            r.get::<_, String>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, Option<String>>(12)?,
            r.get::<_, Option<String>>(13)?,
            r.get::<_, Option<String>>(14)?,
            r.get::<_, String>(15)?,
            r.get::<_, String>(16)?,
        ))
    })?;

    let mut out = Vec::new();
    for item in rows {
        let (
            id,
            platform,
            account_type,
            external_account_id,
            parent_account_id,
            display_name,
            username,
            avatar_url,
            connection_status,
            capability_state,
            capability_reason,
            granted_scopes,
            vault_access_ref,
            stored_health,
            access_expires_at,
            created_at,
            updated_at,
        ) = item?;

        let has_secret = match vault_access_ref.as_deref() {
            Some(ref_key) if !ref_key.is_empty() => vault.get_secret(ref_key)?.is_some(),
            _ => false,
        };
        let token_health = if account_type == "facebook_profile" {
            "healthy".to_string()
        } else {
            compute_token_health(
                has_secret,
                stored_health.as_deref(),
                access_expires_at.as_deref(),
            )
        };

        out.push(SocialAccountSummary {
            id,
            platform,
            account_type,
            external_account_id,
            parent_account_id,
            display_name,
            username,
            avatar_url,
            connection_status,
            capability_state,
            capability_reason,
            granted_scopes,
            token_health,
            access_expires_at,
            created_at,
            updated_at,
        });
    }
    Ok(out)
}

pub fn get_account(
    conn: &Connection,
    vault: &dyn CredentialVault,
    account_id: &str,
) -> PublisherResult<Option<SocialAccountSummary>> {
    let all = list_accounts(conn, vault)?;
    Ok(all.into_iter().find(|a| a.id == account_id))
}

pub fn get_access_token(
    conn: &Connection,
    vault: &dyn CredentialVault,
    account_id: &str,
) -> PublisherResult<String> {
    let vault_ref: String = conn
        .query_row(
            "SELECT vault_access_ref FROM social_tokens_metadata WHERE account_id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .map_err(|_| PublisherError::NotFound(format!("token metadata not found for account {account_id}")))?;
    vault
        .get_secret(&vault_ref)?
        .ok_or_else(|| PublisherError::OAuth(format!("access token missing from vault for account {account_id}")))
}

pub fn get_refresh_token(
    conn: &Connection,
    vault: &dyn CredentialVault,
    account_id: &str,
) -> PublisherResult<Option<String>> {
    let vault_ref: Option<String> = conn
        .query_row(
            "SELECT vault_refresh_ref FROM social_tokens_metadata WHERE account_id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .ok();
    match vault_ref {
        Some(r) if !r.is_empty() => vault.get_secret(&r),
        _ => Ok(None),
    }
}

pub fn mark_account_auth_required(conn: &Connection, account_id: &str, health: &str) -> PublisherResult<()> {
    let now = utc_now_iso();
    conn.execute(
        "UPDATE social_accounts SET connection_status = 'auth_required', updated_at = ?1 WHERE id = ?2",
        params![now, account_id],
    )?;
    conn.execute(
        "UPDATE social_tokens_metadata SET token_health = ?1, updated_at = ?2 WHERE account_id = ?3",
        params![health, now, account_id],
    )?;
    Ok(())
}

pub fn disconnect_account(
    conn: &mut Connection,
    vault: &dyn CredentialVault,
    account_id: &str,
) -> PublisherResult<()> {
    let refs: Option<(String, String)> = conn
        .query_row(
            "SELECT vault_access_ref, vault_refresh_ref FROM social_tokens_metadata WHERE account_id = ?1",
            params![account_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    if let Some((acc_ref, ref_ref)) = refs {
        if !acc_ref.is_empty() {
            let _ = vault.delete_secret(&acc_ref);
        }
        if !ref_ref.is_empty() {
            let _ = vault.delete_secret(&ref_ref);
        }
    }
    let tx = conn.transaction()?;
    let deleted = tx.execute("DELETE FROM social_accounts WHERE id = ?1", params![account_id])?;
    if deleted == 0 {
        return Err(PublisherError::NotFound(format!("account {account_id} not found")));
    }
    write_log(
        &tx,
        None,
        None,
        "info",
        "account_disconnected",
        &format!("Account disconnected: {account_id}"),
        None,
        None,
    )?;
    tx.commit()?;
    Ok(())
}
