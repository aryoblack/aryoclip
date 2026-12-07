use std::sync::Arc;

use aryoclip_lib::publisher::account_manager::{
    get_access_token, list_accounts, upsert_connected_account, UpsertAccountInput,
};
use aryoclip_lib::publisher::audit_logger::redact_secrets;
use aryoclip_lib::publisher::credential_vault::InMemoryVault;
use aryoclip_lib::publisher::facebook_adapter::FacebookAdapter;
use aryoclip_lib::publisher::media_manager::validate_video_path;
use aryoclip_lib::publisher::migrations::{open_db, run_migrations, seed_default_settings};
use aryoclip_lib::publisher::oauth_manager::OAuthStateStore;
use aryoclip_lib::publisher::provider_traits::{
    AccountType, CapabilityState, MediaMetadata, ProviderErrorKind, ProviderPlatform,
    PublishRequest, RemotePublishState, SocialProvider, TargetType, TokenBundle,
};
use aryoclip_lib::publisher::publish_queue::{
    claim_next_due_targets, create_publish_job, get_job_with_targets, CreatePublishJobInput,
    CreateTargetInput,
};
use aryoclip_lib::publisher::retry_manager::decide_retry;
use aryoclip_lib::publisher::tiktok_adapter::{compute_chunk_plan, TikTokAdapter};
use aryoclip_lib::publisher::upload_worker::process_claimed_target;
use aryoclip_lib::publisher::PublisherError;
use chrono::{Duration, Utc};
use tempfile::{NamedTempFile, TempDir};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn setup_test_db() -> (NamedTempFile, rusqlite::Connection, Arc<InMemoryVault>) {
    let tmp = NamedTempFile::new().unwrap();
    let mut conn = open_db(tmp.path()).unwrap();
    run_migrations(&mut conn).unwrap();
    seed_default_settings(&conn).unwrap();
    (tmp, conn, Arc::new(InMemoryVault::new()))
}

fn seed_account(
    conn: &mut rusqlite::Connection,
    vault: &InMemoryVault,
    platform: ProviderPlatform,
    account_type: AccountType,
    ext_id: &str,
    name: &str,
    token: &str,
) -> String {
    let acc = upsert_connected_account(
        conn,
        vault,
        UpsertAccountInput {
            platform,
            account_type,
            external_account_id: ext_id.into(),
            parent_account_id: None,
            display_name: name.into(),
            username: ext_id.into(),
            avatar_url: String::new(),
            connection_status: "connected".into(),
            capability_state: CapabilityState::Ready,
            capability_reason: "ready".into(),
            metadata_json: "{}".into(),
        },
        Some(&TokenBundle {
            access_token: token.into(),
            refresh_token: Some(format!("rft.{token}")),
            token_type: "Bearer".into(),
            scopes: vec!["video.publish".into()],
            access_expires_at: Some((Utc::now() + Duration::hours(12)).format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            refresh_expires_at: None,
        }),
    )
    .unwrap();
    acc.id
}

#[test]
fn multiple_accounts_have_isolated_tokens() {
    let (_tmp, mut conn, vault) = setup_test_db();
    let a1 = seed_account(&mut conn, &vault, ProviderPlatform::Tiktok, AccountType::TiktokCreator, "tt1", "TT One", "act.token_one_123456");
    let a2 = seed_account(&mut conn, &vault, ProviderPlatform::Tiktok, AccountType::TiktokCreator, "tt2", "TT Two", "act.token_two_789012");

    assert_eq!(get_access_token(&conn, vault.as_ref(), &a1).unwrap(), "act.token_one_123456");
    assert_eq!(get_access_token(&conn, vault.as_ref(), &a2).unwrap(), "act.token_two_789012");
    assert_eq!(list_accounts(&conn, vault.as_ref()).unwrap().len(), 2);
}

#[tokio::test]
async fn oauth_state_mismatch_expiry_and_single_use() {
    let store = OAuthStateStore::new();
    let redir = "http://127.0.0.1:45555/oauth/callback/tiktok".to_string();
    let sess = store.create_session(ProviderPlatform::Tiktok, redir.clone(), 60).await.unwrap();

    // Wrong state rejected
    assert!(store.consume_session(ProviderPlatform::Tiktok, "wrong-state", &redir).await.is_err());
    // Wrong platform rejected
    assert!(store.consume_session(ProviderPlatform::Facebook, &sess.state, &redir).await.is_err());
    // Wrong redirect rejected
    assert!(store.consume_session(ProviderPlatform::Tiktok, &sess.state, "http://127.0.0.1:45555/other").await.is_err());

    // Valid consumption succeeds once, then fails on replay
    let s2 = store.create_session(ProviderPlatform::Tiktok, redir.clone(), 60).await.unwrap();
    assert!(store.consume_session(ProviderPlatform::Tiktok, &s2.state, &redir).await.is_ok());
    assert!(store.consume_session(ProviderPlatform::Tiktok, &s2.state, &redir).await.is_err());

    // Expired state rejected
    let exp = store.create_session(ProviderPlatform::Tiktok, redir.clone(), -5).await.unwrap();
    assert!(store.consume_session(ProviderPlatform::Tiktok, &exp.state, &redir).await.is_err());
}

#[test]
fn facebook_personal_profile_is_not_supported() {
    let (_tmp, mut conn, vault) = setup_test_db();
    let cap = FacebookAdapter::personal_profile_capability();
    assert_eq!(cap.state, CapabilityState::NotSupported);
    assert!(cap.supported_targets.is_empty());

    let profile_acc = upsert_connected_account(
        &mut conn,
        vault.as_ref(),
        UpsertAccountInput {
            platform: ProviderPlatform::Facebook,
            account_type: AccountType::FacebookProfile,
            external_account_id: "me".into(),
            parent_account_id: None,
            display_name: "Personal Profile".into(),
            username: String::new(),
            avatar_url: String::new(),
            connection_status: "not_supported".into(),
            capability_state: CapabilityState::NotSupported,
            capability_reason: cap.reason,
            metadata_json: "{}".into(),
        },
        None,
    )
    .unwrap();

    let res = create_publish_job(
        &mut conn,
        CreatePublishJobInput {
            clip_id: None,
            title: "Test".into(),
            caption: "Cap".into(),
            hashtags: vec![],
            video_path: "C:/video.mp4".into(),
            thumbnail_path: None,
            priority: 0,
            scheduled_at: None,
            timezone: "UTC".into(),
            catch_up_policy: "publish_immediately".into(),
            save_as_draft: false,
            targets: vec![CreateTargetInput {
                account_id: profile_acc.id,
                target_type: TargetType::FacebookPersonalProfile,
                platform_options: serde_json::json!({}),
                user_consent_confirmed: true,
                is_aigc: false,
            }],
        },
    );
    assert!(matches!(res, Err(PublisherError::Unsupported(_))));
}

#[tokio::test]
async fn facebook_page_reels_mocked_workflow() {
    let server = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let vid = dir.path().join("reel.mp4");
    std::fs::write(&vid, b"fake-mp4-video-bytes").unwrap();

    Mock::given(method("POST"))
        .and(path("/v22.0/page-123/video_reels"))
        .and(wiremock::matchers::body_string_contains("upload_phase=start"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "video_id": "fb_reel_999",
            "upload_url": format!("{}/rupload/fb_reel_999", server.uri())
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/rupload/fb_reel_999"))
        .and(header("Authorization", "OAuth EAA_PAGE_TOKEN_123456"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"success": true})))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v22.0/page-123/video_reels"))
        .and(wiremock::matchers::body_string_contains("upload_phase=finish"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"success": true})))
        .mount(&server)
        .await;

    let adapter = FacebookAdapter::with_base_url(reqwest::Client::new(), server.uri(), "v22.0");
    let req = PublishRequest {
        target_id: "t1".into(),
        job_id: "j1".into(),
        account_id: "a1".into(),
        external_account_id: "page-123".into(),
        target_type: TargetType::FacebookPageReel,
        title: "Reel".into(),
        caption: "Hello Reels".into(),
        hashtags: vec!["aryoclip".into()],
        media: MediaMetadata {
            file_path: vid.to_string_lossy().to_string(),
            file_size_bytes: 20,
            duration_sec: Some(15.0),
            width: Some(1080),
            height: Some(1920),
            mime_type: "video/mp4".into(),
        },
        platform_options: serde_json::json!({}),
        user_consent_confirmed: true,
        is_aigc: false,
        idempotency_key: "k1".into(),
    };

    let init = adapter.init_upload("EAA_PAGE_TOKEN_123456", &req).await.unwrap();
    assert_eq!(init.provider_publish_id, "fb_reel_999");
    adapter.upload_media("EAA_PAGE_TOKEN_123456", &req, &init, &vid).await.unwrap();
    let fin = adapter.finalize_publish("EAA_PAGE_TOKEN_123456", &req, &init).await.unwrap();
    assert_eq!(fin.state, RemotePublishState::Published);
    assert_eq!(fin.provider_post_id.as_deref(), Some("fb_reel_999"));
}

#[tokio::test]
async fn tiktok_creator_info_audit_restriction_and_chunked_upload() {
    let server = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let vid = dir.path().join("tt.mp4");
    std::fs::write(&vid, vec![0x41u8; 64]).unwrap();

    Mock::given(method("POST"))
        .and(path("/v2/post/publish/creator_info/query/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "creator_avatar_url": "https://example.com/a.jpg",
                "creator_username": "aryo",
                "creator_nickname": "Aryo",
                "privacy_level_options": ["PUBLIC_TO_EVERYONE", "SELF_ONLY"],
                "comment_disabled": false,
                "duet_disabled": false,
                "stitch_disabled": false,
                "max_video_post_duration_sec": 60
            },
            "error": {"code": "ok", "message": ""}
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/post/publish/video/init/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "publish_id": "tt_pub_1",
                "upload_url": format!("{}/tt_upload/tt_pub_1", server.uri())
            },
            "error": {"code": "ok", "message": ""}
        })))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/tt_upload/tt_pub_1"))
        .and(header("Content-Range", "bytes 0-63/64"))
        .respond_with(ResponseTemplate::new(201))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/post/publish/status/fetch/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "status": "PUBLISH_COMPLETE",
                "publicaly_available_post_id": ["7123456789"]
            },
            "error": {"code": "ok", "message": ""}
        })))
        .mount(&server)
        .await;

    let unaudited = TikTokAdapter::with_base_url(
        reqwest::Client::new(),
        server.uri(),
        CapabilityState::UnauditedPrivateOnly,
    );
    let creator = unaudited.query_creator_info("act.tt_123456").await.unwrap();
    assert_eq!(creator.max_video_post_duration_sec, 60);

    // Public privacy rejected when unaudited
    let mut req = PublishRequest {
        target_id: "t1".into(),
        job_id: "j1".into(),
        account_id: "a1".into(),
        external_account_id: "aryo".into(),
        target_type: TargetType::TiktokDirectPost,
        title: "Test".into(),
        caption: "Cap".into(),
        hashtags: vec!["aryoclip".into()],
        media: MediaMetadata {
            file_path: vid.to_string_lossy().to_string(),
            file_size_bytes: 64,
            duration_sec: Some(30.0),
            width: None,
            height: None,
            mime_type: "video/mp4".into(),
        },
        platform_options: serde_json::json!({"privacy_level": "PUBLIC_TO_EVERYONE"}),
        user_consent_confirmed: true,
        is_aigc: true,
        idempotency_key: "k1".into(),
    };
    assert!(matches!(unaudited.validate_publish_request(&req, &creator), Err(PublisherError::Unsupported(_))));

    // Missing consent rejected
    req.platform_options = serde_json::json!({"privacy_level": "SELF_ONLY"});
    req.user_consent_confirmed = false;
    assert!(matches!(unaudited.validate_publish_request(&req, &creator), Err(PublisherError::Validation(_))));

    // Duration > max rejected
    req.user_consent_confirmed = true;
    req.media.duration_sec = Some(120.0);
    assert!(matches!(unaudited.validate_publish_request(&req, &creator), Err(PublisherError::Validation(_))));

    // Valid SELF_ONLY flow succeeds
    req.media.duration_sec = Some(30.0);
    let init = unaudited.init_upload("act.tt_123456", &req).await.unwrap();
    unaudited.upload_media("act.tt_123456", &req, &init, &vid).await.unwrap();
    let st = unaudited.finalize_publish("act.tt_123456", &req, &init).await.unwrap();
    assert_eq!(st.state, RemotePublishState::Published);
    assert_eq!(st.provider_post_id.as_deref(), Some("7123456789"));

    // Multi-chunk plan check (> 64 MiB)
    let (chunk_sz, count) = compute_chunk_plan(75 * 1024 * 1024).unwrap();
    assert_eq!(chunk_sz, 10 * 1024 * 1024);
    assert_eq!(count, 8);
}

#[test]
fn queue_atomic_claim_lease_recovery_missed_schedule_and_partial_success() {
    let (_tmp, mut conn, vault) = setup_test_db();
    let dir = TempDir::new().unwrap();
    let vid = dir.path().join("clip.mp4");
    std::fs::write(&vid, b"mp4bytes").unwrap();

    let fb_id = seed_account(&mut conn, &vault, ProviderPlatform::Facebook, AccountType::FacebookPage, "pg1", "FB Page", "EAA_PAGE_123456");
    let tt_id = seed_account(&mut conn, &vault, ProviderPlatform::Tiktok, AccountType::TiktokCreator, "tt1", "TT Creator", "act.TT_123456");

    // Create a multi-target job
    let job = create_publish_job(
        &mut conn,
        CreatePublishJobInput {
            clip_id: None,
            title: "Multi Target".into(),
            caption: "Cap".into(),
            hashtags: vec![],
            video_path: vid.to_string_lossy().to_string(),
            thumbnail_path: None,
            priority: 1,
            scheduled_at: None,
            timezone: "UTC".into(),
            catch_up_policy: "publish_immediately".into(),
            save_as_draft: false,
            targets: vec![
                CreateTargetInput {
                    account_id: fb_id.clone(),
                    target_type: TargetType::FacebookPageReel,
                    platform_options: serde_json::json!({}),
                    user_consent_confirmed: true,
                    is_aigc: false,
                },
                CreateTargetInput {
                    account_id: tt_id.clone(),
                    target_type: TargetType::TiktokDirectPost,
                    platform_options: serde_json::json!({"privacy_level": "SELF_ONLY"}),
                    user_consent_confirmed: true,
                    is_aigc: false,
                },
            ],
        },
    )
    .unwrap();

    // Claim atomically
    let claimed = claim_next_due_targets(&mut conn, "worker-1", 10, 300, 60).unwrap();
    assert_eq!(claimed.len(), 2);
    // Second claim gets nothing while leased
    let claimed2 = claim_next_due_targets(&mut conn, "worker-2", 10, 300, 60).unwrap();
    assert!(claimed2.is_empty());

    // Simulate one target PUBLISHED and one target FAILED -> PARTIAL_SUCCESS
    let t_fb = &job.targets[0].id;
    let t_tt = &job.targets[1].id;
    conn.execute("UPDATE publish_targets SET status = 'PUBLISHED', provider_post_id = 'fb_1' WHERE id = ?1", [t_fb]).unwrap();
    conn.execute("UPDATE publish_targets SET status = 'FAILED', last_error = 'TikTok err' WHERE id = ?1", [t_tt]).unwrap();
    let overall = aryoclip_lib::publisher::publish_queue::recompute_job_overall_status(&conn, &job.id).unwrap();
    assert_eq!(overall, "PARTIAL_SUCCESS");

    // Verify published target was NOT overwritten
    let updated = get_job_with_targets(&conn, &job.id).unwrap().unwrap();
    assert_eq!(updated.targets.iter().find(|t| &t.id == t_fb).unwrap().status, "PUBLISHED");
    assert_eq!(updated.targets.iter().find(|t| &t.id == t_tt).unwrap().status, "FAILED");

    // Missed schedule with skip_if_missed
    let past = (Utc::now() - Duration::minutes(120)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let missed_job = create_publish_job(
        &mut conn,
        CreatePublishJobInput {
            clip_id: None,
            title: "Missed".into(),
            caption: "".into(),
            hashtags: vec![],
            video_path: vid.to_string_lossy().to_string(),
            thumbnail_path: None,
            priority: 0,
            scheduled_at: Some(past),
            timezone: "UTC".into(),
            catch_up_policy: "skip_if_missed".into(),
            save_as_draft: false,
            targets: vec![CreateTargetInput {
                account_id: fb_id,
                target_type: TargetType::FacebookPageFeed,
                platform_options: serde_json::json!({}),
                user_consent_confirmed: true,
                is_aigc: false,
            }],
        },
    )
    .unwrap();
    let claimed_missed = claim_next_due_targets(&mut conn, "worker-1", 10, 300, 60).unwrap();
    assert!(claimed_missed.is_empty());
    let after_skip = get_job_with_targets(&conn, &missed_job.id).unwrap().unwrap();
    assert_eq!(after_skip.targets[0].status, "CANCELLED");
}

#[test]
fn retry_classification_and_security_path_traversal() {
    let auth_err = PublisherError::Provider {
        kind: ProviderErrorKind::Authorization,
        message: "token expired".into(),
        code: Some("190".into()),
        retry_after_secs: None,
        request_id: None,
    };
    assert_eq!(decide_retry(&auth_err, 1, 5).next_status, "AUTH_REQUIRED");

    let rate_err = PublisherError::Provider {
        kind: ProviderErrorKind::RateLimit,
        message: "too many requests".into(),
        code: Some("429".into()),
        retry_after_secs: Some(120),
        request_id: None,
    };
    let d = decide_retry(&rate_err, 1, 5);
    assert_eq!(d.next_status, "RETRY_WAIT");
    assert!(d.next_retry_at.is_some());

    // Path traversal rejected
    assert!(validate_video_path("../../secret.mp4", &[]).is_err());

    // Redaction check
    let leaked = redact_secrets("access_token=EAA1234567890abcdef&code=oauth_code_999999");
    assert!(!leaked.contains("EAA1234567890abcdef"));
    assert!(!leaked.contains("oauth_code_999999"));

    let _ = process_claimed_target;
}
