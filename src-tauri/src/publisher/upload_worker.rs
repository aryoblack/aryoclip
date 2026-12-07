//! Upload worker executing claimed publish targets with idempotent provider reconciliation.

use std::path::PathBuf;

use rusqlite::{params, Connection};

use crate::publisher::account_manager::{get_access_token, mark_account_auth_required};
use crate::publisher::audit_logger::{redact_secrets, write_log};
use crate::publisher::credential_vault::CredentialVault;
use crate::publisher::facebook_adapter::FacebookAdapter;
use crate::publisher::media_manager::{inspect_video_file, validate_video_path};
use crate::publisher::provider_traits::{
    CapabilityState, ProviderPlatform, PublishRequest, RemotePublishState, SocialProvider,
    TargetType,
};
use crate::publisher::publish_queue::{recompute_job_overall_status, ClaimedTarget};
use crate::publisher::retry_manager::decide_retry;
use crate::publisher::tiktok_adapter::TikTokAdapter;
use crate::publisher::{utc_now_iso, PublisherError, PublisherResult};

pub async fn process_claimed_target(
    conn: &Connection,
    vault: &dyn CredentialVault,
    http: &reqwest::Client,
    claimed: &ClaimedTarget,
    graph_api_version: &str,
    tiktok_audit_state: CapabilityState,
) -> PublisherResult<()> {
    let provider: Box<dyn SocialProvider> = match claimed.platform.as_str() {
        "facebook" => Box::new(FacebookAdapter::new(http.clone(), graph_api_version)),
        "tiktok" => Box::new(TikTokAdapter::new(http.clone(), tiktok_audit_state)),
        other => {
            return Err(PublisherError::Unsupported(format!(
                "unsupported platform: {other}"
            )))
        }
    };

    let res = execute_with_provider(conn, vault, provider.as_ref(), claimed).await;
    if let Err(err) = res {
        let decision = decide_retry(&err, claimed.attempts + 1, claimed.max_attempts);
        let safe_err = redact_secrets(&err.to_string());
        let now = utc_now_iso();
        let (code, req_id) = match &err {
            PublisherError::Provider { code, request_id, .. } => (code.clone(), request_id.clone()),
            _ => (None, None),
        };

        conn.execute(
            "UPDATE publish_targets
             SET status = ?1, error_code = ?2, error_category = ?3, last_error = ?4,
                 next_retry_at = ?5, provider_request_id = COALESCE(?6, provider_request_id),
                 lease_owner = NULL, lease_expires_at = NULL, updated_at = ?7
             WHERE id = ?8",
            params![
                decision.next_status,
                code,
                decision.category.as_str(),
                safe_err,
                decision.next_retry_at,
                req_id,
                now,
                claimed.target_id,
            ],
        )?;
        if decision.should_mark_auth_required {
            let _ = mark_account_auth_required(conn, &claimed.account_id, "expired");
        }
        let _ = write_log(
            conn,
            Some(&claimed.job_id),
            Some(&claimed.target_id),
            "error",
            "publish_failed",
            &format!("Target transition -> {}: {}", decision.next_status, safe_err),
            None,
            req_id.as_deref(),
        );
        let _ = recompute_job_overall_status(conn, &claimed.job_id);
    }
    Ok(())
}

pub async fn execute_with_provider(
    conn: &Connection,
    vault: &dyn CredentialVault,
    provider: &dyn SocialProvider,
    claimed: &ClaimedTarget,
) -> PublisherResult<()> {
    let access_token = get_access_token(conn, vault, &claimed.account_id)?;
    let target_type = parse_target_type(&claimed.target_type)?;

    // 1. Reconcile existing provider_publish_id before any re-upload (prevents duplicate publishing)
    if let Some(existing_pub_id) = claimed.provider_publish_id.as_deref().filter(|s| !s.is_empty()) {
        write_log(
            conn,
            Some(&claimed.job_id),
            Some(&claimed.target_id),
            "info",
            "reconcile_provider",
            &format!("Reconciling existing provider_publish_id={existing_pub_id} before retry"),
            None,
            None,
        )?;
        let st = provider
            .fetch_publish_status(&access_token, &claimed.external_account_id, existing_pub_id)
            .await?;
        match st.state {
            RemotePublishState::Published => {
                mark_published(conn, claimed, st.provider_post_id, st.provider_post_url, st.request_id)?;
                return Ok(());
            }
            RemotePublishState::Processing => {
                return poll_until_terminal(conn, provider, &access_token, claimed, existing_pub_id).await;
            }
            RemotePublishState::NeedsUserAction => {
                return Err(PublisherError::Provider {
                    kind: crate::publisher::provider_traits::ProviderErrorKind::UserActionRequired,
                    message: st.fail_reason.unwrap_or_else(|| "User action required in provider app".into()),
                    code: None,
                    retry_after_secs: None,
                    request_id: st.request_id,
                });
            }
            RemotePublishState::Failed => {
                // Provider confirmed previous publish_id failed, safe to re-initialize
            }
        }
    }

    // 2. Validate media path & inspect metadata
    let safe_path = validate_video_path(&claimed.video_path, &[])?;
    let media = inspect_video_file(&safe_path, None)?;
    let hashtags: Vec<String> = serde_json::from_str(&claimed.hashtags_json).unwrap_or_default();
    let platform_options: serde_json::Value =
        serde_json::from_str(&claimed.platform_options_json).unwrap_or_else(|_| serde_json::json!({}));

    let req = PublishRequest {
        target_id: claimed.target_id.clone(),
        job_id: claimed.job_id.clone(),
        account_id: claimed.account_id.clone(),
        external_account_id: claimed.external_account_id.clone(),
        target_type,
        title: claimed.title.clone(),
        caption: claimed.caption.clone(),
        hashtags,
        media,
        platform_options,
        user_consent_confirmed: claimed.user_consent_confirmed,
        is_aigc: claimed.is_aigc,
        idempotency_key: claimed.idempotency_key.clone(),
    };

    // 3. Init upload & persist provider_publish_id immediately
    let init = provider.init_upload(&access_token, &req).await?;
    conn.execute(
        "UPDATE publish_targets
         SET status = 'UPLOADING', provider_publish_id = ?1, provider_request_id = ?2, updated_at = ?3
         WHERE id = ?4",
        params![
            init.provider_publish_id,
            init.request_id,
            utc_now_iso(),
            claimed.target_id,
        ],
    )?;
    let _ = recompute_job_overall_status(conn, &claimed.job_id);
    write_log(
        conn,
        Some(&claimed.job_id),
        Some(&claimed.target_id),
        "info",
        "upload_initialized",
        &format!("Initialized upload provider_publish_id={}", init.provider_publish_id),
        None,
        init.request_id.as_deref(),
    )?;

    // 4. Upload video media
    let upload_req_id = provider
        .upload_media(&access_token, &req, &init, &PathBuf::from(&safe_path))
        .await?;

    conn.execute(
        "UPDATE publish_targets SET status = 'PUBLISHING', provider_request_id = COALESCE(?1, provider_request_id), updated_at = ?2 WHERE id = ?3",
        params![upload_req_id, utc_now_iso(), claimed.target_id],
    )?;
    let _ = recompute_job_overall_status(conn, &claimed.job_id);

    // 5. Finalize & poll status
    let fin = provider.finalize_publish(&access_token, &req, &init).await?;
    match fin.state {
        RemotePublishState::Published => {
            mark_published(conn, claimed, fin.provider_post_id, fin.provider_post_url, fin.request_id)?;
            Ok(())
        }
        RemotePublishState::Processing => {
            poll_until_terminal(conn, provider, &access_token, claimed, &init.provider_publish_id).await
        }
        RemotePublishState::NeedsUserAction => Err(PublisherError::Provider {
            kind: crate::publisher::provider_traits::ProviderErrorKind::UserActionRequired,
            message: fin.fail_reason.unwrap_or_else(|| "User action required".into()),
            code: None,
            retry_after_secs: None,
            request_id: fin.request_id,
        }),
        RemotePublishState::Failed => Err(PublisherError::Provider {
            kind: crate::publisher::provider_traits::ProviderErrorKind::Permanent,
            message: fin.fail_reason.unwrap_or_else(|| "Provider publish failed".into()),
            code: None,
            retry_after_secs: None,
            request_id: fin.request_id,
        }),
    }
}

async fn poll_until_terminal(
    conn: &Connection,
    provider: &dyn SocialProvider,
    access_token: &str,
    claimed: &ClaimedTarget,
    publish_id: &str,
) -> PublisherResult<()> {
    let intervals = [2u64, 4, 6, 8, 10, 12];
    for wait in intervals {
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        let st = provider
            .fetch_publish_status(access_token, &claimed.external_account_id, publish_id)
            .await?;
        match st.state {
            RemotePublishState::Published => {
                mark_published(conn, claimed, st.provider_post_id, st.provider_post_url, st.request_id)?;
                return Ok(());
            }
            RemotePublishState::Processing => continue,
            RemotePublishState::NeedsUserAction => {
                return Err(PublisherError::Provider {
                    kind: crate::publisher::provider_traits::ProviderErrorKind::UserActionRequired,
                    message: st.fail_reason.unwrap_or_else(|| "User action required".into()),
                    code: None,
                    retry_after_secs: None,
                    request_id: st.request_id,
                });
            }
            RemotePublishState::Failed => {
                return Err(PublisherError::Provider {
                    kind: crate::publisher::provider_traits::ProviderErrorKind::Permanent,
                    message: st.fail_reason.unwrap_or_else(|| "Publish failed during processing".into()),
                    code: None,
                    retry_after_secs: None,
                    request_id: st.request_id,
                });
            }
        }
    }
    Err(PublisherError::Provider {
        kind: crate::publisher::provider_traits::ProviderErrorKind::Retryable,
        message: "Provider publish status still processing; will reconcile on next poll".into(),
        code: None,
        retry_after_secs: Some(20),
        request_id: None,
    })
}

fn mark_published(
    conn: &Connection,
    claimed: &ClaimedTarget,
    post_id: Option<String>,
    post_url: Option<String>,
    request_id: Option<String>,
) -> PublisherResult<()> {
    let now = utc_now_iso();
    conn.execute(
        "UPDATE publish_targets
         SET status = 'PUBLISHED', provider_post_id = ?1, provider_post_url = ?2,
             provider_request_id = COALESCE(?3, provider_request_id),
             published_at = ?4, last_error = NULL, lease_owner = NULL, lease_expires_at = NULL, updated_at = ?4
         WHERE id = ?5",
        params![post_id, post_url, request_id, now, claimed.target_id],
    )?;
    write_log(
        conn,
        Some(&claimed.job_id),
        Some(&claimed.target_id),
        "info",
        "published",
        &format!(
            "Successfully published ({}) post_id={}",
            claimed.platform,
            post_id.as_deref().unwrap_or("unknown")
        ),
        Some(200),
        request_id.as_deref(),
    )?;
    recompute_job_overall_status(conn, &claimed.job_id)?;
    Ok(())
}

fn parse_target_type(raw: &str) -> PublisherResult<TargetType> {
    match raw {
        "facebook_page_feed" => Ok(TargetType::FacebookPageFeed),
        "facebook_page_reel" => Ok(TargetType::FacebookPageReel),
        "facebook_personal_profile" => Ok(TargetType::FacebookPersonalProfile),
        "tiktok_direct_post" => Ok(TargetType::TiktokDirectPost),
        other => Err(PublisherError::Validation(format!(
            "unknown target_type: {other}"
        ))),
    }
}

pub fn _platform_from_str(s: &str) -> Option<ProviderPlatform> {
    match s {
        "facebook" => Some(ProviderPlatform::Facebook),
        "tiktok" => Some(ProviderPlatform::Tiktok),
        _ => None,
    }
}
