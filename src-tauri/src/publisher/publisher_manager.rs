//! High-level publisher facade coordinating OAuth, accounts, settings, queue, and worker control.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::params;
use tokio::net::TcpListener;

use crate::publisher::account_manager::{
    disconnect_account, get_access_token, list_accounts, upsert_connected_account,
    SocialAccountSummary, UpsertAccountInput,
};
use crate::publisher::background_scheduler::{
    get_service_status, set_os_startup_enabled, start_background_worker, stop_background_worker,
    ServiceStatus,
};
use crate::publisher::credential_vault::{CredentialVault, OsKeyringVault};
use crate::publisher::facebook_adapter::{FacebookAdapter, DEFAULT_GRAPH_API_VERSION};
use crate::publisher::migrations::{open_db, run_migrations, seed_default_settings};
use crate::publisher::oauth_manager::{
    await_loopback_callback, build_authorize_url, exchange_code_for_tokens,
    vault_client_id_key, vault_client_secret_key, OAuthAppConfig, OAuthStartResponse,
    OAuthStateStore,
};
use crate::publisher::provider_traits::{
    AccountType, CapabilityState, CreatorInfo, ProviderPlatform, TokenBundle,
};
use crate::publisher::publish_queue::{
    create_publish_job, list_jobs_with_targets, set_target_action, CreatePublishJobInput,
    PublishJobWithTargets,
};
use crate::publisher::status_monitor::{get_overview, list_logs, PublishLogEntry, PublisherOverview};
use crate::publisher::tiktok_adapter::TikTokAdapter;
use crate::publisher::{resolve_db_path, utc_now_iso, PublisherError, PublisherResult};

pub struct PublisherManager {
    data_dir: PathBuf,
    vault: Arc<dyn CredentialVault>,
    http: reqwest::Client,
    oauth_states: OAuthStateStore,
}

impl PublisherManager {
    pub fn new(data_dir: PathBuf) -> PublisherResult<Self> {
        let db_path = resolve_db_path(&data_dir);
        let mut conn = open_db(&db_path)?;
        run_migrations(&mut conn)?;
        seed_default_settings(&conn)?;

        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()?;

        Ok(Self {
            data_dir,
            vault: Arc::new(OsKeyringVault::new()),
            http,
            oauth_states: OAuthStateStore::new(),
        })
    }

    fn db(&self) -> PublisherResult<rusqlite::Connection> {
        open_db(&resolve_db_path(&self.data_dir))
    }

    pub fn get_settings(&self) -> PublisherResult<HashMap<String, serde_json::Value>> {
        let conn = self.db()?;
        let mut stmt = conn.prepare("SELECT key, value_json FROM publisher_settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (k, v) = row?;
            out.insert(k, serde_json::from_str(&v).unwrap_or(serde_json::Value::Null));
        }
        Ok(out)
    }

    pub fn update_setting(&self, key: &str, value: serde_json::Value) -> PublisherResult<()> {
        let conn = self.db()?;
        if key == "startup_opt_in" {
            let enabled = value.as_bool().unwrap_or(false);
            set_os_startup_enabled(enabled)?;
        }
        conn.execute(
            "INSERT INTO publisher_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, serde_json::to_string(&value)?, utc_now_iso()],
        )?;
        Ok(())
    }

    pub fn get_oauth_app_config(&self, platform: ProviderPlatform) -> PublisherResult<OAuthAppConfig> {
        let settings = self.get_settings()?;
        let client_id = self
            .vault
            .get_secret(&vault_client_id_key(platform))?
            .unwrap_or_default();
        let has_client_secret = self
            .vault
            .get_secret(&vault_client_secret_key(platform))?
            .is_some();
        let broker_url = settings
            .get("oauth_broker_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let graph_api_version = settings
            .get("graph_api_version")
            .and_then(|v| v.as_str())
            .unwrap_or(DEFAULT_GRAPH_API_VERSION)
            .to_string();
        Ok(OAuthAppConfig {
            client_id,
            has_client_secret,
            broker_url,
            graph_api_version,
        })
    }

    pub fn save_oauth_app_credentials(
        &self,
        platform: ProviderPlatform,
        client_id: &str,
        client_secret: Option<&str>,
    ) -> PublisherResult<()> {
        self.vault
            .set_secret(&vault_client_id_key(platform), client_id.trim())?;
        if let Some(sec) = client_secret {
            if !sec.trim().is_empty() {
                self.vault
                    .set_secret(&vault_client_secret_key(platform), sec.trim())?;
            }
        }
        Ok(())
    }

    /// Starts an OAuth 2.0 loopback flow and spawns the single-shot callback receiver.
    pub async fn start_oauth_flow(
        self: &Arc<Self>,
        platform: ProviderPlatform,
    ) -> PublisherResult<OAuthStartResponse> {
        let cfg = self.get_oauth_app_config(platform)?;
        let settings = self.get_settings()?;
        let port = settings
            .get("oauth_callback_port")
            .and_then(|v| v.as_u64())
            .filter(|&p| p > 0 && p <= 65535)
            .unwrap_or(38451) as u16;
        let listener = TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| {
            PublisherError::OAuth(format!(
                "Failed to bind OAuth callback listener on 127.0.0.1:{port}: {e}"
            ))
        })?;
        let path = format!("/oauth/callback/{}", platform.as_str());
        let redirect_uri = format!("http://127.0.0.1:{port}{path}");

        let session = self
            .oauth_states
            .create_session(platform, redirect_uri.clone(), 600)
            .await?;
        let auth_url = build_authorize_url(platform, &cfg.client_id, &session, &cfg.graph_api_version)?;
        let expires_at = session.expires_at.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let state = session.state.clone();

        let mgr = Arc::clone(self);
        let expected_redirect = redirect_uri.clone();
        tokio::spawn(async move {
            if let Ok((code, cb_state)) = await_loopback_callback(listener, &path, 300).await {
                if let Ok(consumed) = mgr
                    .oauth_states
                    .consume_session(platform, &cb_state, &expected_redirect)
                    .await
                {
                    if let Ok(tokens) = exchange_code_for_tokens(
                        &mgr.http,
                        mgr.vault.as_ref(),
                        platform,
                        &code,
                        &consumed,
                        &cfg.broker_url,
                        &cfg.graph_api_version,
                    )
                    .await
                    {
                        let _ = mgr.complete_oauth_connection(platform, tokens, &cfg.graph_api_version).await;
                    }
                }
            }
        });

        Ok(OAuthStartResponse {
            auth_url,
            state,
            redirect_uri,
            expires_at,
        })
    }

    async fn complete_oauth_connection(
        &self,
        platform: ProviderPlatform,
        tokens: TokenBundle,
        graph_api_version: &str,
    ) -> PublisherResult<()> {
        let mut conn = self.db()?;
        match platform {
            ProviderPlatform::Facebook => {
                let fb = FacebookAdapter::new(self.http.clone(), graph_api_version);
                let pages = fb.discover_pages(&tokens.access_token).await?;
                for page in pages {
                    let page_tok = TokenBundle {
                        access_token: page.page_access_token,
                        refresh_token: None,
                        token_type: "Bearer".into(),
                        scopes: tokens.scopes.clone(),
                        access_expires_at: tokens.access_expires_at.clone(),
                        refresh_expires_at: None,
                    };
                    upsert_connected_account(
                        &mut conn,
                        self.vault.as_ref(),
                        UpsertAccountInput {
                            platform: ProviderPlatform::Facebook,
                            account_type: AccountType::FacebookPage,
                            external_account_id: page.page_id,
                            parent_account_id: None,
                            display_name: page.name,
                            username: page.username,
                            avatar_url: page.avatar_url,
                            connection_status: if page.can_publish {
                                "connected".into()
                            } else {
                                "disabled".into()
                            },
                            capability_state: if page.can_publish {
                                CapabilityState::Ready
                            } else {
                                CapabilityState::NotSupported
                            },
                            capability_reason: if page.can_publish {
                                "Facebook Page Feed & Reels ready".into()
                            } else {
                                "Page missing CREATE_CONTENT/MANAGE task".into()
                            },
                            metadata_json: serde_json::json!({ "tasks": page.tasks }).to_string(),
                        },
                        Some(&page_tok),
                    )?;
                }
                // Record personal profile capability check as NOT_SUPPORTED
                let cap = FacebookAdapter::personal_profile_capability();
                let _ = upsert_connected_account(
                    &mut conn,
                    self.vault.as_ref(),
                    UpsertAccountInput {
                        platform: ProviderPlatform::Facebook,
                        account_type: AccountType::FacebookProfile,
                        external_account_id: "personal_profile_unavailable".into(),
                        parent_account_id: None,
                        display_name: "Facebook Personal Profile (Unsupported)".into(),
                        username: String::new(),
                        avatar_url: String::new(),
                        connection_status: "not_supported".into(),
                        capability_state: cap.state,
                        capability_reason: cap.reason,
                        metadata_json: "{}".into(),
                    },
                    None,
                );
            }
            ProviderPlatform::Tiktok => {
                let audit_state = self.tiktok_audit_state(&conn);
                let tt = TikTokAdapter::new(self.http.clone(), audit_state);
                let creator = tt.query_creator_info(&tokens.access_token).await?;
                let ext_id = if creator.creator_username.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    creator.creator_username.clone()
                };
                upsert_connected_account(
                    &mut conn,
                    self.vault.as_ref(),
                    UpsertAccountInput {
                        platform: ProviderPlatform::Tiktok,
                        account_type: AccountType::TiktokCreator,
                        external_account_id: ext_id,
                        parent_account_id: None,
                        display_name: if creator.creator_nickname.is_empty() {
                            creator.creator_username.clone()
                        } else {
                            creator.creator_nickname.clone()
                        },
                        username: creator.creator_username,
                        avatar_url: creator.creator_avatar_url,
                        connection_status: "connected".into(),
                        capability_state: audit_state,
                        capability_reason: if audit_state == CapabilityState::UnauditedPrivateOnly {
                            "Unaudited TikTok client: restricted to SELF_ONLY private posts".into()
                        } else {
                            "TikTok Direct Post ready".into()
                        },
                        metadata_json: serde_json::json!({
                            "max_video_post_duration_sec": creator.max_video_post_duration_sec,
                            "privacy_level_options": creator.privacy_level_options,
                        })
                        .to_string(),
                    },
                    Some(&tokens),
                )?;
            }
        }
        Ok(())
    }

    fn tiktok_audit_state(&self, conn: &rusqlite::Connection) -> CapabilityState {
        let val: String = conn
            .query_row(
                "SELECT value_json FROM publisher_settings WHERE key = 'tiktok_audit_status'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| serde_json::from_str::<String>(&s).ok())
            .unwrap_or_else(|| "unaudited_private_only".into());
        match val.as_str() {
            "ready" => CapabilityState::Ready,
            "disabled_pending_approval" => CapabilityState::DisabledPendingApproval,
            _ => CapabilityState::UnauditedPrivateOnly,
        }
    }

    pub fn list_accounts(&self) -> PublisherResult<Vec<SocialAccountSummary>> {
        let conn = self.db()?;
        list_accounts(&conn, self.vault.as_ref())
    }

    pub fn disconnect_account(&self, account_id: &str) -> PublisherResult<()> {
        let mut conn = self.db()?;
        disconnect_account(&mut conn, self.vault.as_ref(), account_id)
    }

    pub async fn fetch_tiktok_creator_info(&self, account_id: &str) -> PublisherResult<CreatorInfo> {
        let conn = self.db()?;
        let token = get_access_token(&conn, self.vault.as_ref(), account_id)?;
        let audit_state = self.tiktok_audit_state(&conn);
        let tt = TikTokAdapter::new(self.http.clone(), audit_state);
        tt.query_creator_info(&token).await
    }

    pub fn create_job(&self, input: CreatePublishJobInput) -> PublisherResult<PublishJobWithTargets> {
        let mut conn = self.db()?;
        create_publish_job(&mut conn, input)
    }

    pub fn list_jobs(&self, limit: usize) -> PublisherResult<Vec<PublishJobWithTargets>> {
        let conn = self.db()?;
        list_jobs_with_targets(&conn, limit)
    }

    pub fn target_action(&self, target_id: &str, action: &str) -> PublisherResult<()> {
        let conn = self.db()?;
        set_target_action(&conn, target_id, action)
    }

    pub fn overview(&self) -> PublisherResult<PublisherOverview> {
        let conn = self.db()?;
        get_overview(&conn)
    }

    pub fn logs(
        &self,
        job_id: Option<&str>,
        target_id: Option<&str>,
        limit: usize,
    ) -> PublisherResult<Vec<PublishLogEntry>> {
        let conn = self.db()?;
        list_logs(&conn, job_id, target_id, limit)
    }

    pub async fn service_status(&self) -> ServiceStatus {
        get_service_status(&self.data_dir).await
    }

    pub async fn start_service(&self) -> PublisherResult<ServiceStatus> {
        start_background_worker(&self.data_dir).await
    }

    pub async fn stop_service(&self) -> PublisherResult<ServiceStatus> {
        stop_background_worker(&self.data_dir).await
    }
}

pub fn parse_platform(raw: &str) -> PublisherResult<ProviderPlatform> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "facebook" => Ok(ProviderPlatform::Facebook),
        "tiktok" => Ok(ProviderPlatform::Tiktok),
        other => Err(PublisherError::Validation(format!("unknown platform: {other}"))),
    }
}
