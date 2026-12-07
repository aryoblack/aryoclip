//! Official Meta Graph API adapter for Facebook Pages (Feed & Reels).
//! Personal profile publishing is explicitly marked NOT_SUPPORTED because Meta Graph API
//! does not provide an authorized endpoint for personal profile publishing.

use std::path::Path;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;

use crate::publisher::audit_logger::redact_secrets;
use crate::publisher::provider_traits::{
    AccountCapability, AccountType, CapabilityState, ProviderErrorKind, ProviderPlatform,
    PublishInitResult, PublishRequest, PublishStatusResult, RemotePublishState, SocialProvider,
    TargetType,
};
use crate::publisher::{PublisherError, PublisherResult};

pub const DEFAULT_GRAPH_API_BASE: &str = "https://graph.facebook.com";
pub const DEFAULT_GRAPH_API_VERSION: &str = "v22.0";
const FB_CHUNK_SIZE: usize = 4 * 1024 * 1024; // 4 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredFacebookPage {
    pub page_id: String,
    pub name: String,
    pub username: String,
    pub avatar_url: String,
    pub tasks: Vec<String>,
    pub can_publish: bool,
    pub page_access_token: String,
}

#[derive(Debug, Clone)]
pub struct FacebookAdapter {
    http: reqwest::Client,
    api_base: String,
    api_version: String,
}

impl FacebookAdapter {
    pub fn new(http: reqwest::Client, api_version: impl Into<String>) -> Self {
        Self {
            http,
            api_base: DEFAULT_GRAPH_API_BASE.to_string(),
            api_version: api_version.into(),
        }
    }

    pub fn with_base_url(
        http: reqwest::Client,
        api_base: impl Into<String>,
        api_version: impl Into<String>,
    ) -> Self {
        Self {
            http,
            api_base: api_base.into().trim_end_matches('/').to_string(),
            api_version: api_version.into(),
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}/{}",
            self.api_base,
            self.api_version,
            path.trim_start_matches('/')
        )
    }

    /// Discovers Facebook Pages accessible via `/me/accounts` and checks `CREATE_CONTENT` / `MANAGE` tasks.
    pub async fn discover_pages(&self, user_access_token: &str) -> PublisherResult<Vec<DiscoveredFacebookPage>> {
        let resp = self
            .http
            .get(self.endpoint("me/accounts"))
            .query(&[
                ("fields", "id,name,username,tasks,access_token,picture{url}"),
                ("access_token", user_access_token),
            ])
            .send()
            .await?;

        let status = resp.status();
        let req_id = extract_request_id(resp.headers());
        let body: serde_json::Value = resp.json().await?;
        if !status.is_success() {
            return Err(map_graph_error(status.as_u16(), &body, req_id));
        }

        let mut pages = Vec::new();
        if let Some(arr) = body["data"].as_array() {
            for item in arr {
                let page_id = item["id"].as_str().unwrap_or("").to_string();
                let name = item["name"].as_str().unwrap_or("Facebook Page").to_string();
                let username = item["username"].as_str().unwrap_or("").to_string();
                let avatar_url = item["picture"]["data"]["url"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                let tasks: Vec<String> = item["tasks"]
                    .as_array()
                    .map(|t| {
                        t.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let can_publish = tasks.iter().any(|t| t == "CREATE_CONTENT" || t == "MANAGE");
                let page_access_token = item["access_token"].as_str().unwrap_or("").to_string();
                if !page_id.is_empty() && !page_access_token.is_empty() {
                    pages.push(DiscoveredFacebookPage {
                        page_id,
                        name,
                        username,
                        avatar_url,
                        tasks,
                        can_publish,
                        page_access_token,
                    });
                }
            }
        }
        Ok(pages)
    }

    /// Official personal profile capability assessment.
    pub fn personal_profile_capability() -> AccountCapability {
        AccountCapability {
            platform: ProviderPlatform::Facebook,
            account_type: AccountType::FacebookProfile,
            state: CapabilityState::NotSupported,
            reason: "Meta Graph API does not provide an authorized endpoint to publish posts or Reels to personal Facebook profiles (publish_actions was removed). Connect a Facebook Page with CREATE_CONTENT permission instead.".to_string(),
            supported_targets: vec![],
        }
    }
}

#[async_trait]
impl SocialProvider for FacebookAdapter {
    fn platform(&self) -> ProviderPlatform {
        ProviderPlatform::Facebook
    }

    async fn validate_account(&self, access_token: &str, external_account_id: &str) -> PublisherResult<bool> {
        let resp = self
            .http
            .get(self.endpoint(external_account_id))
            .query(&[("fields", "id,name"), ("access_token", access_token)])
            .send()
            .await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(true);
        }
        let req_id = extract_request_id(resp.headers());
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        Err(map_graph_error(status.as_u16(), &body, req_id))
    }

    async fn discover_capabilities(
        &self,
        _access_token: &str,
        account_type: AccountType,
    ) -> PublisherResult<AccountCapability> {
        match account_type {
            AccountType::FacebookProfile => Ok(Self::personal_profile_capability()),
            AccountType::FacebookPage => Ok(AccountCapability {
                platform: ProviderPlatform::Facebook,
                account_type: AccountType::FacebookPage,
                state: CapabilityState::Ready,
                reason: "Facebook Page Feed and Page Reels publishing enabled via Meta Graph API.".to_string(),
                supported_targets: vec![TargetType::FacebookPageFeed, TargetType::FacebookPageReel],
            }),
            _ => Err(PublisherError::Unsupported(
                "invalid account_type for FacebookAdapter".into(),
            )),
        }
    }

    async fn init_upload(
        &self,
        access_token: &str,
        req: &PublishRequest,
    ) -> PublisherResult<PublishInitResult> {
        match req.target_type {
            TargetType::FacebookPersonalProfile => {
                return Err(PublisherError::Unsupported(
                    Self::personal_profile_capability().reason,
                ));
            }
            TargetType::FacebookPageReel => {
                let resp = self
                    .http
                    .post(self.endpoint(&format!("{}/video_reels", req.external_account_id)))
                    .form(&[
                        ("upload_phase", "start"),
                        ("access_token", access_token),
                    ])
                    .send()
                    .await?;
                let status = resp.status();
                let req_id = extract_request_id(resp.headers());
                let body: serde_json::Value = resp.json().await?;
                if !status.is_success() {
                    return Err(map_graph_error(status.as_u16(), &body, req_id));
                }
                let video_id = body["video_id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| PublisherError::Provider {
                        kind: ProviderErrorKind::Permanent,
                        message: "Facebook Reels init missing video_id".into(),
                        code: None,
                        retry_after_secs: None,
                        request_id: req_id.clone(),
                    })?
                    .to_string();
                let upload_url = body["upload_url"].as_str().map(String::from);
                Ok(PublishInitResult {
                    provider_publish_id: video_id,
                    upload_url,
                    chunk_size: None,
                    total_chunk_count: Some(1),
                    request_id: req_id,
                })
            }
            TargetType::FacebookPageFeed => {
                let file_size = req.media.file_size_bytes.to_string();
                let resp = self
                    .http
                    .post(self.endpoint(&format!("{}/videos", req.external_account_id)))
                    .form(&[
                        ("upload_phase", "start"),
                        ("file_size", file_size.as_str()),
                        ("access_token", access_token),
                    ])
                    .send()
                    .await?;
                let status = resp.status();
                let req_id = extract_request_id(resp.headers());
                let body: serde_json::Value = resp.json().await?;
                if !status.is_success() {
                    return Err(map_graph_error(status.as_u16(), &body, req_id));
                }
                let session_id = body["upload_session_id"]
                    .as_str()
                    .or_else(|| body["video_id"].as_str())
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| PublisherError::Provider {
                        kind: ProviderErrorKind::Permanent,
                        message: "Facebook Page video init missing upload_session_id".into(),
                        code: None,
                        retry_after_secs: None,
                        request_id: req_id.clone(),
                    })?
                    .to_string();
                Ok(PublishInitResult {
                    provider_publish_id: session_id,
                    upload_url: None,
                    chunk_size: Some(FB_CHUNK_SIZE as u64),
                    total_chunk_count: None,
                    request_id: req_id,
                })
            }
            _ => Err(PublisherError::Unsupported("unsupported target_type for Facebook".into())),
        }
    }

    async fn upload_media(
        &self,
        access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
        video_path: &Path,
    ) -> PublisherResult<Option<String>> {
        match req.target_type {
            TargetType::FacebookPageReel => {
                let upload_url = init.upload_url.as_deref().ok_or_else(|| PublisherError::Provider {
                    kind: ProviderErrorKind::Permanent,
                    message: "Facebook Reels init did not return upload_url".into(),
                    code: None,
                    retry_after_secs: None,
                    request_id: init.request_id.clone(),
                })?;
                let bytes = tokio::fs::read(video_path).await?;
                let file_len = bytes.len().to_string();
                let resp = self
                    .http
                    .post(upload_url)
                    .header("Authorization", format!("OAuth {access_token}"))
                    .header("offset", "0")
                    .header("file_size", file_len)
                    .body(bytes)
                    .send()
                    .await?;
                let status = resp.status();
                let req_id = extract_request_id(resp.headers());
                let body: serde_json::Value = resp.json().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(map_graph_error(status.as_u16(), &body, req_id));
                }
                Ok(req_id)
            }
            TargetType::FacebookPageFeed => {
                let mut file = tokio::fs::File::open(video_path).await?;
                let mut offset: u64 = 0;
                let mut buf = vec![0u8; FB_CHUNK_SIZE];
                let mut last_req_id = None;
                loop {
                    let n = file.read(&mut buf).await?;
                    if n == 0 {
                        break;
                    }
                    let chunk = buf[..n].to_vec();
                    let part = reqwest::multipart::Part::bytes(chunk)
                        .file_name("video.mp4")
                        .mime_str("video/mp4")
                        .map_err(|e| PublisherError::Validation(e.to_string()))?;
                    let form = reqwest::multipart::Form::new()
                        .text("upload_phase", "transfer")
                        .text("upload_session_id", init.provider_publish_id.clone())
                        .text("start_offset", offset.to_string())
                        .text("access_token", access_token.to_string())
                        .part("video_file_chunk", part);
                    let resp = self
                        .http
                        .post(self.endpoint(&format!("{}/videos", req.external_account_id)))
                        .multipart(form)
                        .send()
                        .await?;
                    let status = resp.status();
                    let req_id = extract_request_id(resp.headers());
                    let body: serde_json::Value = resp.json().await.unwrap_or_default();
                    if !status.is_success() {
                        return Err(map_graph_error(status.as_u16(), &body, req_id));
                    }
                    last_req_id = req_id;
                    offset += n as u64;
                }
                Ok(last_req_id)
            }
            _ => Err(PublisherError::Unsupported("unsupported target_type for Facebook".into())),
        }
    }

    async fn finalize_publish(
        &self,
        access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
    ) -> PublisherResult<PublishStatusResult> {
        let description = compose_caption(&req.caption, &req.hashtags);
        match req.target_type {
            TargetType::FacebookPageReel => {
                let resp = self
                    .http
                    .post(self.endpoint(&format!("{}/video_reels", req.external_account_id)))
                    .form(&[
                        ("upload_phase", "finish"),
                        ("video_id", init.provider_publish_id.as_str()),
                        ("video_state", "PUBLISHED"),
                        ("description", description.as_str()),
                        ("access_token", access_token),
                    ])
                    .send()
                    .await?;
                let status = resp.status();
                let req_id = extract_request_id(resp.headers());
                let body: serde_json::Value = resp.json().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(map_graph_error(status.as_u16(), &body, req_id));
                }
                Ok(PublishStatusResult {
                    state: RemotePublishState::Published,
                    provider_post_id: Some(init.provider_publish_id.clone()),
                    provider_post_url: Some(format!(
                        "https://www.facebook.com/reel/{}",
                        init.provider_publish_id
                    )),
                    fail_reason: None,
                    request_id: req_id,
                })
            }
            TargetType::FacebookPageFeed => {
                let resp = self
                    .http
                    .post(self.endpoint(&format!("{}/videos", req.external_account_id)))
                    .form(&[
                        ("upload_phase", "finish"),
                        ("upload_session_id", init.provider_publish_id.as_str()),
                        ("title", req.title.as_str()),
                        ("description", description.as_str()),
                        ("published", "true"),
                        ("access_token", access_token),
                    ])
                    .send()
                    .await?;
                let status = resp.status();
                let req_id = extract_request_id(resp.headers());
                let body: serde_json::Value = resp.json().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(map_graph_error(status.as_u16(), &body, req_id));
                }
                let post_id = body["id"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| init.provider_publish_id.clone());
                Ok(PublishStatusResult {
                    state: RemotePublishState::Published,
                    provider_post_id: Some(post_id.clone()),
                    provider_post_url: Some(format!(
                        "https://www.facebook.com/{}/videos/{}",
                        req.external_account_id, post_id
                    )),
                    fail_reason: None,
                    request_id: req_id,
                })
            }
            _ => Err(PublisherError::Unsupported("unsupported target_type for Facebook".into())),
        }
    }

    async fn fetch_publish_status(
        &self,
        access_token: &str,
        _external_account_id: &str,
        provider_publish_id: &str,
    ) -> PublisherResult<PublishStatusResult> {
        let resp = self
            .http
            .get(self.endpoint(provider_publish_id))
            .query(&[
                ("fields", "id,status,permalink_url"),
                ("access_token", access_token),
            ])
            .send()
            .await?;
        let status = resp.status();
        let req_id = extract_request_id(resp.headers());
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        if !status.is_success() {
            return Err(map_graph_error(status.as_u16(), &body, req_id));
        }

        let phase_status = body["status"]["publishing_phase"]["status"]
            .as_str()
            .or_else(|| body["status"]["video_status"].as_str())
            .unwrap_or("complete");
        let state = match phase_status {
            "complete" | "ready" => RemotePublishState::Published,
            "error" => RemotePublishState::Failed,
            _ => RemotePublishState::Processing,
        };
        Ok(PublishStatusResult {
            state,
            provider_post_id: body["id"].as_str().map(String::from),
            provider_post_url: body["permalink_url"].as_str().map(String::from),
            fail_reason: if state == RemotePublishState::Failed {
                Some("Facebook video processing failed".into())
            } else {
                None
            },
            request_id: req_id,
        })
    }
}

fn compose_caption(caption: &str, hashtags: &[String]) -> String {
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
    if tags.is_empty() {
        caption.trim().to_string()
    } else if caption.trim().is_empty() {
        tags.join(" ")
    } else {
        format!("{}\n\n{}", caption.trim(), tags.join(" "))
    }
}

fn extract_request_id(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get("x-fb-trace-id")
        .or_else(|| headers.get("x-fb-debug"))
        .and_then(|v| v.to_str().ok())
        .map(String::from)
}

fn map_graph_error(http_status: u16, body: &serde_json::Value, request_id: Option<String>) -> PublisherError {
    let err = &body["error"];
    let code = err["code"].as_i64().map(|c| c.to_string());
    let msg = redact_secrets(
        err["message"]
            .as_str()
            .unwrap_or("Meta Graph API error"),
    );

    let kind = match (http_status, err["code"].as_i64()) {
        (401, _) | (_, Some(190)) | (_, Some(102)) => ProviderErrorKind::Authorization,
        (429, _) | (_, Some(4)) | (_, Some(17)) | (_, Some(32)) | (_, Some(613)) => {
            ProviderErrorKind::RateLimit
        }
        (403, _) | (_, Some(200)) | (_, Some(10)) => ProviderErrorKind::UserActionRequired,
        (s, _) if s >= 500 => ProviderErrorKind::Retryable,
        _ => ProviderErrorKind::Permanent,
    };

    PublisherError::Provider {
        kind,
        message: msg,
        code,
        retry_after_secs: if kind == ProviderErrorKind::RateLimit {
            Some(60)
        } else {
            None
        },
        request_id,
    }
}
