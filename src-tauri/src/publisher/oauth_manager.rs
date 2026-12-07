//! OAuth 2.0 flow manager: PKCE (S256), cryptographic state validation, TTL,
//! exact redirect URI validation, secure local callback listener, and token refresh/revocation.

use std::collections::HashMap;
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use url::Url;

use crate::publisher::credential_vault::CredentialVault;
use crate::publisher::provider_traits::{ProviderPlatform, TokenBundle};
use crate::publisher::{PublisherError, PublisherResult};

pub const FACEBOOK_SCOPES: &[&str] = &[
    "pages_show_list",
    "pages_read_engagement",
    "pages_manage_posts",
];

pub const TIKTOK_SCOPES: &[&str] = &["user.info.basic", "video.publish"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthStartResponse {
    pub auth_url: String,
    pub state: String,
    pub redirect_uri: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct PendingOAuthSession {
    pub platform: ProviderPlatform,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthAppConfig {
    pub client_id: String,
    pub has_client_secret: bool,
    pub broker_url: String,
    pub graph_api_version: String,
}

pub fn vault_client_id_key(platform: ProviderPlatform) -> String {
    format!("aryoclip:oauth:{}:client_id", platform.as_str())
}

pub fn vault_client_secret_key(platform: ProviderPlatform) -> String {
    format!("aryoclip:oauth:{}:client_secret", platform.as_str())
}

pub fn generate_random_token(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Validates that a redirect URI is strictly loopback (`127.0.0.1` or `localhost`) over HTTP.
pub fn validate_loopback_redirect_uri(uri: &str) -> PublisherResult<Url> {
    let parsed = Url::parse(uri)
        .map_err(|e| PublisherError::OAuth(format!("invalid redirect_uri: {e}")))?;
    if parsed.scheme() != "http" {
        return Err(PublisherError::OAuth("loopback redirect_uri must use http://".into()));
    }
    let host = parsed.host_str().unwrap_or("");
    if host != "127.0.0.1" && host != "localhost" {
        return Err(PublisherError::OAuth("redirect_uri must bind to 127.0.0.1 or localhost".into()));
    }
    if parsed.port().is_none() {
        return Err(PublisherError::OAuth("redirect_uri must specify an explicit port".into()));
    }
    Ok(parsed)
}

#[derive(Default)]
pub struct OAuthStateStore {
    sessions: Arc<RwLock<HashMap<String, PendingOAuthSession>>>,
}

impl OAuthStateStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn create_session(
        &self,
        platform: ProviderPlatform,
        redirect_uri: String,
        ttl_seconds: i64,
    ) -> PublisherResult<PendingOAuthSession> {
        validate_loopback_redirect_uri(&redirect_uri)?;
        let state = generate_random_token(24);
        let code_verifier = generate_random_token(48);
        let session = PendingOAuthSession {
            platform,
            state: state.clone(),
            code_verifier,
            redirect_uri,
            expires_at: Utc::now() + Duration::seconds(ttl_seconds),
        };
        let mut guard = self.sessions.write().await;
        // Purge expired sessions
        let now = Utc::now();
        guard.retain(|_, v| v.expires_at > now);
        guard.insert(state, session.clone());
        Ok(session)
    }

    /// Consumes and validates a pending OAuth session (single-use, state-matched, non-expired).
    pub async fn consume_session(
        &self,
        platform: ProviderPlatform,
        state: &str,
        redirect_uri: &str,
    ) -> PublisherResult<PendingOAuthSession> {
        let mut guard = self.sessions.write().await;
        let session = guard
            .remove(state)
            .ok_or_else(|| PublisherError::OAuth("invalid or already-used OAuth state".into()))?;
        if session.platform != platform {
            return Err(PublisherError::OAuth("OAuth state platform mismatch".into()));
        }
        if session.redirect_uri != redirect_uri {
            return Err(PublisherError::OAuth("OAuth redirect_uri mismatch".into()));
        }
        if session.expires_at <= Utc::now() {
            return Err(PublisherError::OAuth("OAuth state expired".into()));
        }
        Ok(session)
    }
}

pub fn build_authorize_url(
    platform: ProviderPlatform,
    client_id: &str,
    session: &PendingOAuthSession,
    graph_api_version: &str,
) -> PublisherResult<String> {
    if client_id.trim().is_empty() {
        return Err(PublisherError::OAuth(format!(
            "OAuth client_id for {} is not configured",
            platform.as_str()
        )));
    }
    let challenge = pkce_challenge_s256(&session.code_verifier);
    match platform {
        ProviderPlatform::Facebook => {
            let mut u = Url::parse(&format!(
                "https://www.facebook.com/{graph_api_version}/dialog/oauth"
            ))
            .map_err(|e| PublisherError::OAuth(e.to_string()))?;
            u.query_pairs_mut()
                .append_pair("client_id", client_id.trim())
                .append_pair("redirect_uri", &session.redirect_uri)
                .append_pair("state", &session.state)
                .append_pair("scope", &FACEBOOK_SCOPES.join(","))
                .append_pair("response_type", "code")
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            Ok(u.to_string())
        }
        ProviderPlatform::Tiktok => {
            let mut u = Url::parse("https://www.tiktok.com/v2/auth/authorize/")
                .map_err(|e| PublisherError::OAuth(e.to_string()))?;
            u.query_pairs_mut()
                .append_pair("client_key", client_id.trim())
                .append_pair("redirect_uri", &session.redirect_uri)
                .append_pair("state", &session.state)
                .append_pair("scope", &TIKTOK_SCOPES.join(","))
                .append_pair("response_type", "code")
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            Ok(u.to_string())
        }
    }
}

/// Binds a single-shot loopback HTTP listener to receive the OAuth authorization callback.
pub async fn await_loopback_callback(
    listener: TcpListener,
    expected_path: &str,
    timeout_secs: u64,
) -> PublisherResult<(String, String)> {
    let accept_fut = async {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let mut buf = vec![0u8; 8192];
            let n = socket.read(&mut buf).await?;
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("/");
            let parsed = Url::parse(&format!("http://127.0.0.1{path_and_query}"))
                .map_err(|e| PublisherError::OAuth(format!("malformed callback request: {e}")))?;

            if parsed.path() != expected_path {
                let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found";
                let _ = socket.write_all(resp.as_bytes()).await;
                continue;
            }

            let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
            if let Some(err) = params.get("error") {
                let desc = params.get("error_description").cloned().unwrap_or_default();
                let html = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><h3>OAuth Authorization Cancelled or Failed</h3><p>You may close this window and return to AryoClip.</p></body></html>";
                let _ = socket.write_all(html.as_bytes()).await;
                return Err(PublisherError::OAuth(format!("provider returned error: {err} {desc}")));
            }

            let code = params
                .get("code")
                .cloned()
                .ok_or_else(|| PublisherError::OAuth("callback missing authorization code".into()))?;
            let state = params
                .get("state")
                .cloned()
                .ok_or_else(|| PublisherError::OAuth("callback missing state".into()))?;

            let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><h3>Authorization Received</h3><p>Returning to AryoClip. You may close this browser tab.</p></body></html>";
            let _ = socket.write_all(html.as_bytes()).await;
            return Ok((code, state));
        }
    };

    tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), accept_fut)
        .await
        .map_err(|_| PublisherError::OAuth("OAuth callback timed out".into()))?
}

/// Exchanges an authorization code for tokens via either a configured OAuth broker
/// or vault-stored developer app credentials (never shipped in frontend JS).
pub async fn exchange_code_for_tokens(
    http: &reqwest::Client,
    vault: &dyn CredentialVault,
    platform: ProviderPlatform,
    code: &str,
    session: &PendingOAuthSession,
    broker_url: &str,
    graph_api_version: &str,
) -> PublisherResult<TokenBundle> {
    if !broker_url.trim().is_empty() {
        let resp = http
            .post(broker_url.trim())
            .json(&serde_json::json!({
                "platform": platform.as_str(),
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": session.redirect_uri,
                "code_verifier": session.code_verifier,
            }))
            .send()
            .await?;
        let status = resp.status();
        let body: serde_json::Value = resp.json().await?;
        if !status.is_success() {
            return Err(PublisherError::OAuth(format!(
                "OAuth broker HTTP {}: {}",
                status,
                body.get("error").and_then(|v| v.as_str()).unwrap_or("exchange failed")
            )));
        }
        return parse_token_response(platform, &body);
    }

    let client_id = vault
        .get_secret(&vault_client_id_key(platform))?
        .ok_or_else(|| PublisherError::OAuth("OAuth client_id missing from vault".into()))?;
    let client_secret = vault
        .get_secret(&vault_client_secret_key(platform))?
        .ok_or_else(|| {
            PublisherError::OAuth(
                "OAuth client_secret missing from vault; configure an OAuth broker URL or local app credentials".into(),
            )
        })?;

    match platform {
        ProviderPlatform::Facebook => {
            let resp = http
                .get(format!("https://graph.facebook.com/{graph_api_version}/oauth/access_token"))
                .query(&[
                    ("client_id", client_id.as_str()),
                    ("client_secret", client_secret.as_str()),
                    ("redirect_uri", session.redirect_uri.as_str()),
                    ("code", code),
                    ("code_verifier", session.code_verifier.as_str()),
                ])
                .send()
                .await?;
            let status = resp.status();
            let body: serde_json::Value = resp.json().await?;
            if !status.is_success() {
                return Err(PublisherError::OAuth(format!(
                    "Facebook token exchange HTTP {status}: {}",
                    body["error"]["message"].as_str().unwrap_or("unknown error")
                )));
            }
            parse_token_response(platform, &body)
        }
        ProviderPlatform::Tiktok => {
            let resp = http
                .post("https://open.tiktokapis.com/v2/oauth/token/")
                .form(&[
                    ("client_key", client_id.as_str()),
                    ("client_secret", client_secret.as_str()),
                    ("code", code),
                    ("grant_type", "authorization_code"),
                    ("redirect_uri", session.redirect_uri.as_str()),
                    ("code_verifier", session.code_verifier.as_str()),
                ])
                .send()
                .await?;
            let status = resp.status();
            let body: serde_json::Value = resp.json().await?;
            if !status.is_success() || body.get("error").is_some() {
                return Err(PublisherError::OAuth(format!(
                    "TikTok token exchange HTTP {status}: {}",
                    body["error_description"].as_str().unwrap_or("unknown error")
                )));
            }
            parse_token_response(platform, &body)
        }
    }
}

pub async fn refresh_tiktok_token(
    http: &reqwest::Client,
    vault: &dyn CredentialVault,
    refresh_token: &str,
    broker_url: &str,
) -> PublisherResult<TokenBundle> {
    if !broker_url.trim().is_empty() {
        let resp = http
            .post(broker_url.trim())
            .json(&serde_json::json!({
                "platform": "tiktok",
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
            }))
            .send()
            .await?;
        let status = resp.status();
        let body: serde_json::Value = resp.json().await?;
        if !status.is_success() {
            return Err(PublisherError::OAuth(format!("TikTok broker refresh HTTP {status}")));
        }
        return parse_token_response(ProviderPlatform::Tiktok, &body);
    }

    let client_key = vault
        .get_secret(&vault_client_id_key(ProviderPlatform::Tiktok))?
        .ok_or_else(|| PublisherError::OAuth("TikTok client_key missing from vault".into()))?;
    let client_secret = vault
        .get_secret(&vault_client_secret_key(ProviderPlatform::Tiktok))?
        .ok_or_else(|| PublisherError::OAuth("TikTok client_secret missing from vault".into()))?;

    let resp = http
        .post("https://open.tiktokapis.com/v2/oauth/token/")
        .form(&[
            ("client_key", client_key.as_str()),
            ("client_secret", client_secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .send()
        .await?;
    let status = resp.status();
    let body: serde_json::Value = resp.json().await?;
    if !status.is_success() || body.get("error").is_some() {
        return Err(PublisherError::OAuth(format!(
            "TikTok token refresh HTTP {status}: {}",
            body["error_description"].as_str().unwrap_or("refresh failed")
        )));
    }
    parse_token_response(ProviderPlatform::Tiktok, &body)
}

fn parse_token_response(platform: ProviderPlatform, body: &serde_json::Value) -> PublisherResult<TokenBundle> {
    let access_token = body["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PublisherError::OAuth("token response missing access_token".into()))?
        .to_string();
    let refresh_token = body["refresh_token"].as_str().map(String::from);
    let token_type = body["token_type"].as_str().unwrap_or("Bearer").to_string();
    let expires_in = body["expires_in"].as_i64();
    let refresh_expires_in = body["refresh_expires_in"].as_i64();

    let access_expires_at = expires_in
        .map(|s| (Utc::now() + Duration::seconds(s)).format("%Y-%m-%dT%H:%M:%SZ").to_string());
    let refresh_expires_at = refresh_expires_in
        .map(|s| (Utc::now() + Duration::seconds(s)).format("%Y-%m-%dT%H:%M:%SZ").to_string());

    let scopes = body["scope"]
        .as_str()
        .map(|s| {
            s.split([',', ' '])
                .filter(|x| !x.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_else(|| match platform {
            ProviderPlatform::Facebook => FACEBOOK_SCOPES.iter().map(|s| s.to_string()).collect(),
            ProviderPlatform::Tiktok => TIKTOK_SCOPES.iter().map(|s| s.to_string()).collect(),
        });

    Ok(TokenBundle {
        access_token,
        refresh_token,
        token_type,
        scopes,
        access_expires_at,
        refresh_expires_at,
    })
}
