//! Official TikTok Content Posting API (Direct Post v2) adapter.
//! Implements creator_info/query, privacy/interaction/duration validation,
//! explicit user consent, video/init (FILE_UPLOAD), chunked PUT upload, status polling,
//! and audit restriction enforcement.

use std::path::Path;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;

use crate::publisher::audit_logger::redact_secrets;
use crate::publisher::provider_traits::{
    AccountCapability, AccountType, CapabilityState, CreatorInfo, ProviderErrorKind,
    ProviderPlatform, PublishInitResult, PublishRequest, PublishStatusResult, RemotePublishState,
    SocialProvider, TargetType,
};
use crate::publisher::{PublisherError, PublisherResult};

pub const DEFAULT_TIKTOK_API_BASE: &str = "https://open.tiktokapis.com";
const MIN_CHUNK_SIZE: u64 = 5 * 1024 * 1024; // 5 MiB
const DEFAULT_CHUNK_SIZE: u64 = 10 * 1024 * 1024; // 10 MiB
const MAX_SINGLE_CHUNK_SIZE: u64 = 64 * 1024 * 1024; // 64 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TikTokPublishOptions {
    pub privacy_level: String,
    pub disable_comment: bool,
    pub disable_duet: bool,
    pub disable_stitch: bool,
    pub brand_content_toggle: bool,
    pub brand_organic_toggle: bool,
}

#[derive(Debug, Clone)]
pub struct TikTokAdapter {
    http: reqwest::Client,
    api_base: String,
    audit_state: CapabilityState,
}

impl TikTokAdapter {
    pub fn new(http: reqwest::Client, audit_state: CapabilityState) -> Self {
        Self {
            http,
            api_base: DEFAULT_TIKTOK_API_BASE.to_string(),
            audit_state,
        }
    }

    pub fn with_base_url(
        http: reqwest::Client,
        api_base: impl Into<String>,
        audit_state: CapabilityState,
    ) -> Self {
        Self {
            http,
            api_base: api_base.into().trim_end_matches('/').to_string(),
            audit_state,
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}/{}", self.api_base, path.trim_start_matches('/'))
    }

    /// Queries `/v2/post/publish/creator_info/query/` before showing or submitting publish UI.
    pub async fn query_creator_info(&self, access_token: &str) -> PublisherResult<CreatorInfo> {
        let resp = self
            .http
            .post(self.endpoint("v2/post/publish/creator_info/query/"))
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&serde_json::json!({}))
            .send()
            .await?;

        let status = resp.status();
        let req_id = extract_request_id(resp.headers());
        let retry_after = extract_retry_after(resp.headers());
        let body: serde_json::Value = resp.json().await.unwrap_or_default();

        if !status.is_success() || is_tiktok_error(&body) {
            return Err(map_tiktok_error(status.as_u16(), &body, req_id, retry_after));
        }

        let d = &body["data"];
        let privacy_level_options = d["privacy_level_options"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        Ok(CreatorInfo {
            creator_avatar_url: d["creator_avatar_url"].as_str().unwrap_or("").to_string(),
            creator_username: d["creator_username"].as_str().unwrap_or("").to_string(),
            creator_nickname: d["creator_nickname"].as_str().unwrap_or("").to_string(),
            privacy_level_options,
            comment_disabled: d["comment_disabled"].as_bool().unwrap_or(false),
            duet_disabled: d["duet_disabled"].as_bool().unwrap_or(false),
            stitch_disabled: d["stitch_disabled"].as_bool().unwrap_or(false),
            max_video_post_duration_sec: d["max_video_post_duration_sec"].as_u64().unwrap_or(60),
        })
    }

    /// Validates TikTok publish request against creator_info, audit state, duration, and consent.
    pub fn validate_publish_request(
        &self,
        req: &PublishRequest,
        creator: &CreatorInfo,
    ) -> PublisherResult<TikTokPublishOptions> {
        if self.audit_state == CapabilityState::DisabledPendingApproval {
            return Err(PublisherError::Unsupported(
                "TikTok Content Posting API is disabled pending app approval.".into(),
            ));
        }
        if !req.user_consent_confirmed {
            return Err(PublisherError::Validation(
                "Explicit user consent is required before posting to TikTok.".into(),
            ));
        }

        let privacy_level = req.platform_options["privacy_level"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if privacy_level.is_empty() {
            return Err(PublisherError::Validation(
                "TikTok privacy_level must be selected explicitly.".into(),
            ));
        }
        if !creator.privacy_level_options.iter().any(|p| p == &privacy_level) {
            return Err(PublisherError::Validation(format!(
                "Selected privacy_level '{privacy_level}' is not permitted by creator_info ({:?}).",
                creator.privacy_level_options
            )));
        }
        if self.audit_state == CapabilityState::UnauditedPrivateOnly && privacy_level != "SELF_ONLY" {
            return Err(PublisherError::Unsupported(
                "Unaudited TikTok app clients are restricted to private posting (SELF_ONLY) until TikTok audit approval.".into(),
            ));
        }

        if let Some(dur) = req.media.duration_sec {
            if dur > creator.max_video_post_duration_sec as f64 {
                return Err(PublisherError::Validation(format!(
                    "Video duration ({dur:.1}s) exceeds TikTok creator max_video_post_duration_sec ({}s).",
                    creator.max_video_post_duration_sec
                )));
            }
        }

        Ok(TikTokPublishOptions {
            privacy_level,
            disable_comment: creator.comment_disabled
                || req.platform_options["disable_comment"].as_bool().unwrap_or(false),
            disable_duet: creator.duet_disabled
                || req.platform_options["disable_duet"].as_bool().unwrap_or(false),
            disable_stitch: creator.stitch_disabled
                || req.platform_options["disable_stitch"].as_bool().unwrap_or(false),
            brand_content_toggle: req.platform_options["brand_content_toggle"]
                .as_bool()
                .unwrap_or(false),
            brand_organic_toggle: req.platform_options["brand_organic_toggle"]
                .as_bool()
                .unwrap_or(false),
        })
    }
}

/// Computes TikTok FILE_UPLOAD chunking parameters (`chunk_size`, `total_chunk_count`).
pub fn compute_chunk_plan(file_size_bytes: u64) -> PublisherResult<(u64, u32)> {
    if file_size_bytes == 0 {
        return Err(PublisherError::Validation("video file is empty".into()));
    }
    if file_size_bytes <= MAX_SINGLE_CHUNK_SIZE {
        return Ok((file_size_bytes, 1));
    }
    let chunk_size = DEFAULT_CHUNK_SIZE.max(MIN_CHUNK_SIZE);
    let total_chunks = ((file_size_bytes + chunk_size - 1) / chunk_size) as u32;
    Ok((chunk_size, total_chunks))
}

#[async_trait]
impl SocialProvider for TikTokAdapter {
    fn platform(&self) -> ProviderPlatform {
        ProviderPlatform::Tiktok
    }

    async fn validate_account(&self, access_token: &str, _external_account_id: &str) -> PublisherResult<bool> {
        let _ = self.query_creator_info(access_token).await?;
        Ok(true)
    }

    async fn discover_capabilities(
        &self,
        _access_token: &str,
        _account_type: AccountType,
    ) -> PublisherResult<AccountCapability> {
        let (reason, supported) = match self.audit_state {
            CapabilityState::Ready => (
                "TikTok Direct Post approved and ready.".to_string(),
                vec![TargetType::TiktokDirectPost],
            ),
            CapabilityState::UnauditedPrivateOnly => (
                "TikTok client is unaudited: Direct Post is restricted to private (SELF_ONLY) visibility until TikTok audit approval.".to_string(),
                vec![TargetType::TiktokDirectPost],
            ),
            CapabilityState::DisabledPendingApproval | CapabilityState::NotSupported => (
                "TikTok Direct Post is disabled pending video.publish approval.".to_string(),
                vec![],
            ),
        };
        Ok(AccountCapability {
            platform: ProviderPlatform::Tiktok,
            account_type: AccountType::TiktokCreator,
            state: self.audit_state,
            reason,
            supported_targets: supported,
        })
    }

    async fn init_upload(
        &self,
        access_token: &str,
        req: &PublishRequest,
    ) -> PublisherResult<PublishInitResult> {
        let creator = self.query_creator_info(access_token).await?;
        let opts = self.validate_publish_request(req, &creator)?;
        let (chunk_size, total_chunk_count) = compute_chunk_plan(req.media.file_size_bytes)?;

        let title = compose_tiktok_title(&req.title, &req.caption, &req.hashtags);
        let payload = serde_json::json!({
            "post_info": {
                "title": title,
                "privacy_level": opts.privacy_level,
                "disable_duet": opts.disable_duet,
                "disable_comment": opts.disable_comment,
                "disable_stitch": opts.disable_stitch,
                "brand_content_toggle": opts.brand_content_toggle,
                "brand_organic_toggle": opts.brand_organic_toggle,
                "is_aigc": req.is_aigc,
            },
            "source_info": {
                "source": "FILE_UPLOAD",
                "video_size": req.media.file_size_bytes,
                "chunk_size": chunk_size,
                "total_chunk_count": total_chunk_count,
            }
        });

        let resp = self
            .http
            .post(self.endpoint("v2/post/publish/video/init/"))
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&payload)
            .send()
            .await?;

        let status = resp.status();
        let req_id = extract_request_id(resp.headers());
        let retry_after = extract_retry_after(resp.headers());
        let body: serde_json::Value = resp.json().await.unwrap_or_default();

        if !status.is_success() || is_tiktok_error(&body) {
            return Err(map_tiktok_error(status.as_u16(), &body, req_id, retry_after));
        }

        let publish_id = body["data"]["publish_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| PublisherError::Provider {
                kind: ProviderErrorKind::Permanent,
                message: "TikTok video/init missing publish_id".into(),
                code: None,
                retry_after_secs: None,
                request_id: req_id.clone(),
            })?
            .to_string();
        let upload_url = body["data"]["upload_url"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| PublisherError::Provider {
                kind: ProviderErrorKind::Permanent,
                message: "TikTok video/init missing upload_url".into(),
                code: None,
                retry_after_secs: None,
                request_id: req_id.clone(),
            })?
            .to_string();

        Ok(PublishInitResult {
            provider_publish_id: publish_id,
            upload_url: Some(upload_url),
            chunk_size: Some(chunk_size),
            total_chunk_count: Some(total_chunk_count),
            request_id: req_id,
        })
    }

    async fn upload_media(
        &self,
        _access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
        video_path: &Path,
    ) -> PublisherResult<Option<String>> {
        let upload_url = init.upload_url.as_deref().ok_or_else(|| PublisherError::Provider {
            kind: ProviderErrorKind::Permanent,
            message: "missing TikTok upload_url".into(),
            code: None,
            retry_after_secs: None,
            request_id: init.request_id.clone(),
        })?;
        let chunk_size = init.chunk_size.unwrap_or(req.media.file_size_bytes) as usize;
        let total = req.media.file_size_bytes;

        let mut file = tokio::fs::File::open(video_path).await?;
        let mut offset: u64 = 0;
        let mut last_req_id = None;
        let mut buf = vec![0u8; chunk_size];

        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            let start = offset;
            let end = offset + (n as u64) - 1;
            let content_range = format!("bytes {start}-{end}/{total}");
            let chunk = buf[..n].to_vec();

            let resp = self
                .http
                .put(upload_url)
                .header("Content-Type", &req.media.mime_type)
                .header("Content-Length", n.to_string())
                .header("Content-Range", content_range)
                .body(chunk)
                .send()
                .await?;

            let status = resp.status();
            let req_id = extract_request_id(resp.headers());
            if !status.is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(PublisherError::Provider {
                    kind: if status.as_u16() >= 500 || status.as_u16() == 429 {
                        ProviderErrorKind::Retryable
                    } else {
                        ProviderErrorKind::Permanent
                    },
                    message: format!("TikTok chunk upload HTTP {status}: {}", redact_secrets(&text)),
                    code: Some(status.as_u16().to_string()),
                    retry_after_secs: None,
                    request_id: req_id,
                });
            }
            last_req_id = req_id;
            offset += n as u64;
        }

        Ok(last_req_id)
    }

    async fn finalize_publish(
        &self,
        access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
    ) -> PublisherResult<PublishStatusResult> {
        self.fetch_publish_status(access_token, &req.external_account_id, &init.provider_publish_id)
            .await
    }

    async fn fetch_publish_status(
        &self,
        access_token: &str,
        _external_account_id: &str,
        provider_publish_id: &str,
    ) -> PublisherResult<PublishStatusResult> {
        let resp = self
            .http
            .post(self.endpoint("v2/post/publish/status/fetch/"))
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&serde_json::json!({ "publish_id": provider_publish_id }))
            .send()
            .await?;

        let status = resp.status();
        let req_id = extract_request_id(resp.headers());
        let retry_after = extract_retry_after(resp.headers());
        let body: serde_json::Value = resp.json().await.unwrap_or_default();

        if !status.is_success() || is_tiktok_error(&body) {
            return Err(map_tiktok_error(status.as_u16(), &body, req_id, retry_after));
        }

        let d = &body["data"];
        let remote_status = d["status"].as_str().unwrap_or("PROCESSING_UPLOAD");
        let fail_reason = d["fail_reason"].as_str().map(String::from);

        let state = match remote_status {
            "PUBLISH_COMPLETE" => RemotePublishState::Published,
            "SEND_TO_USER_INBOX" => RemotePublishState::NeedsUserAction,
            "FAILED" => RemotePublishState::Failed,
            _ => RemotePublishState::Processing,
        };

        let post_id = d["publicaly_available_post_id"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .map(String::from);

        Ok(PublishStatusResult {
            state,
            provider_post_id: post_id,
            provider_post_url: None,
            fail_reason,
            request_id: req_id,
        })
    }
}

fn compose_tiktok_title(title: &str, caption: &str, hashtags: &[String]) -> String {
    let base = if !caption.trim().is_empty() {
        caption.trim()
    } else {
        title.trim()
    };
    let tags: Vec<String> = hashtags
        .iter()
        .map(|h| {
            let t = h.trim();
            if t.starts_with('#') {
                t.to_string()
            } else {
                format!("#{t}")
            }
        })
        .filter(|h| h.len() > 1)
        .collect();
    let combined = if tags.is_empty() {
        base.to_string()
    } else if base.is_empty() {
        tags.join(" ")
    } else {
        format!("{base} {}", tags.join(" "))
    };
    combined.chars().take(2200).collect()
}

fn extract_request_id(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get("x-tt-logid")
        .and_then(|v| v.to_str().ok())
        .map(String::from)
}

fn extract_retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
}

fn is_tiktok_error(body: &serde_json::Value) -> bool {
    match body["error"]["code"].as_str() {
        Some(c) => !c.is_empty() && c != "ok",
        None => false,
    }
}

fn map_tiktok_error(
    http_status: u16,
    body: &serde_json::Value,
    request_id: Option<String>,
    retry_after: Option<u64>,
) -> PublisherError {
    let code = body["error"]["code"].as_str().map(String::from);
    let msg = redact_secrets(
        body["error"]["message"]
            .as_str()
            .unwrap_or("TikTok Content Posting API error"),
    );

    let kind = match (http_status, code.as_deref()) {
        (401, _) | (_, Some("access_token_invalid")) | (_, Some("scope_not_authorized")) => {
            ProviderErrorKind::Authorization
        }
        (429, _) | (_, Some("rate_limit_exceeded")) | (_, Some("spam_risk_too_many_posts")) => {
            ProviderErrorKind::RateLimit
        }
        (_, Some("unaudited_client_can_only_post_to_private_accounts"))
        | (_, Some("url_ownership_unverified")) => ProviderErrorKind::UserActionRequired,
        (s, _) if s >= 500 => ProviderErrorKind::Retryable,
        _ => ProviderErrorKind::Permanent,
    };

    PublisherError::Provider {
        kind,
        message: msg,
        code,
        retry_after_secs: retry_after.or(if kind == ProviderErrorKind::RateLimit {
            Some(60)
        } else {
            None
        }),
        request_id,
    }
}
