//! Provider-agnostic traits and data contracts for social media adapters.

use std::path::Path;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::publisher::PublisherResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderPlatform {
    Facebook,
    Tiktok,
}

impl ProviderPlatform {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Facebook => "facebook",
            Self::Tiktok => "tiktok",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    FacebookPage,
    FacebookProfile,
    TiktokCreator,
}

impl AccountType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FacebookPage => "facebook_page",
            Self::FacebookProfile => "facebook_profile",
            Self::TiktokCreator => "tiktok_creator",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetType {
    FacebookPageFeed,
    FacebookPageReel,
    FacebookPersonalProfile,
    TiktokDirectPost,
}

impl TargetType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FacebookPageFeed => "facebook_page_feed",
            Self::FacebookPageReel => "facebook_page_reel",
            Self::FacebookPersonalProfile => "facebook_personal_profile",
            Self::TiktokDirectPost => "tiktok_direct_post",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    Ready,
    UnauditedPrivateOnly,
    DisabledPendingApproval,
    NotSupported,
}

impl CapabilityState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::UnauditedPrivateOnly => "unaudited_private_only",
            Self::DisabledPendingApproval => "disabled_pending_approval",
            Self::NotSupported => "not_supported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderErrorKind {
    Retryable,
    Permanent,
    Authorization,
    RateLimit,
    UserActionRequired,
}

impl ProviderErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Retryable => "retryable",
            Self::Permanent => "permanent",
            Self::Authorization => "authorization",
            Self::RateLimit => "rate_limit",
            Self::UserActionRequired => "user_action_required",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountCapability {
    pub platform: ProviderPlatform,
    pub account_type: AccountType,
    pub state: CapabilityState,
    pub reason: String,
    pub supported_targets: Vec<TargetType>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatorInfo {
    pub creator_avatar_url: String,
    pub creator_username: String,
    pub creator_nickname: String,
    pub privacy_level_options: Vec<String>,
    pub comment_disabled: bool,
    pub duet_disabled: bool,
    pub stitch_disabled: bool,
    pub max_video_post_duration_sec: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub scopes: Vec<String>,
    pub access_expires_at: Option<String>,
    pub refresh_expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub file_path: String,
    pub file_size_bytes: u64,
    pub duration_sec: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishRequest {
    pub target_id: String,
    pub job_id: String,
    pub account_id: String,
    pub external_account_id: String,
    pub target_type: TargetType,
    pub title: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub media: MediaMetadata,
    pub platform_options: serde_json::Value,
    pub user_consent_confirmed: bool,
    pub is_aigc: bool,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishInitResult {
    pub provider_publish_id: String,
    pub upload_url: Option<String>,
    pub chunk_size: Option<u64>,
    pub total_chunk_count: Option<u32>,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemotePublishState {
    Processing,
    Published,
    Failed,
    NeedsUserAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishStatusResult {
    pub state: RemotePublishState,
    pub provider_post_id: Option<String>,
    pub provider_post_url: Option<String>,
    pub fail_reason: Option<String>,
    pub request_id: Option<String>,
}

/// Core async provider abstraction implemented by Facebook and TikTok adapters.
#[async_trait]
pub trait SocialProvider: Send + Sync {
    fn platform(&self) -> ProviderPlatform;

    async fn validate_account(&self, access_token: &str, external_account_id: &str) -> PublisherResult<bool>;

    async fn discover_capabilities(
        &self,
        access_token: &str,
        account_type: AccountType,
    ) -> PublisherResult<AccountCapability>;

    async fn init_upload(
        &self,
        access_token: &str,
        req: &PublishRequest,
    ) -> PublisherResult<PublishInitResult>;

    async fn upload_media(
        &self,
        access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
        video_path: &Path,
    ) -> PublisherResult<Option<String>>;

    async fn finalize_publish(
        &self,
        access_token: &str,
        req: &PublishRequest,
        init: &PublishInitResult,
    ) -> PublisherResult<PublishStatusResult>;

    async fn fetch_publish_status(
        &self,
        access_token: &str,
        external_account_id: &str,
        provider_publish_id: &str,
    ) -> PublisherResult<PublishStatusResult>;
}
