use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::background_generator::providers::traits::{
    AiVideoProvider, ProviderCapabilities, VideoJobPollResult, VideoJobSubmitResult,
};
use crate::background_generator::{BgError, BgResult};
use crate::quote::visual_service::VisualAssetService;

/// Generic capability-aware async AI Video provider adapter.
/// Reads endpoint configuration from `background_provider_settings` and API key from OS Keyring.
pub struct CompatAiVideoProvider {
    pub provider_name: String,
    pub base_url: String,
    pub model: String,
    pub max_duration_s: u32,
    client: reqwest::Client,
}

impl CompatAiVideoProvider {
    pub fn new(provider_name: String, base_url: String, model: String, max_duration_s: u32) -> Self {
        Self {
            provider_name,
            base_url,
            model,
            max_duration_s: max_duration_s.clamp(4, 30),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(45))
                .build()
                .unwrap_or_default(),
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.base_url.trim().is_empty()
            && VisualAssetService::read_provider_key(&self.provider_name).is_some()
    }

    fn api_key(&self) -> BgResult<String> {
        VisualAssetService::read_provider_key(&self.provider_name).ok_or_else(|| {
            BgError::Provider(format!(
                "API key untuk AI Video provider '{}' belum dikonfigurasi",
                self.provider_name
            ))
        })
    }
}

#[async_trait]
impl AiVideoProvider for CompatAiVideoProvider {
    fn name(&self) -> &str {
        &self.provider_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            max_duration_s: self.max_duration_s,
            supported_ratios: vec!["9:16".into(), "16:9".into(), "1:1".into()],
            supported_resolutions: vec!["720p".into(), "1080p".into()],
            supports_image_to_video: true,
            supports_text_to_video: true,
        }
    }

    async fn submit_text_to_video(
        &self,
        prompt: &str,
        negative_prompt: &str,
        aspect_ratio: &str,
        duration_s: u32,
    ) -> BgResult<VideoJobSubmitResult> {
        if self.base_url.trim().is_empty() {
            return Err(BgError::Provider(
                "Endpoint Base URL untuk AI Video provider belum diisi".into(),
            ));
        }
        let key = self.api_key()?;
        let url = format!("{}/videos/generations", self.base_url.trim_end_matches('/'));
        let clamped_dur = duration_s.min(self.max_duration_s).max(4);
        let body = json!({
            "model": self.model,
            "prompt": prompt,
            "negative_prompt": negative_prompt,
            "aspect_ratio": aspect_ratio,
            "duration": clamped_dur
        });

        let resp = self.client.post(&url).bearer_auth(key).json(&body).send().await?;
        if resp.status().as_u16() == 429 {
            return Err(BgError::Provider("Kuota/rate limit AI Video provider tercapai (HTTP 429)".into()));
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let txt = resp.text().await.unwrap_or_default();
            return Err(BgError::Provider(format!(
                "AI Video provider error HTTP {code}: {}",
                txt.chars().take(180).collect::<String>()
            )));
        }

        let val: Value = resp.json().await?;
        let job_id = val["id"]
            .as_str()
            .or_else(|| val["job_id"].as_str())
            .unwrap_or("")
            .to_string();
        let immediate_url = val["video_url"]
            .as_str()
            .or_else(|| val["data"][0]["url"].as_str())
            .map(String::from);

        Ok(VideoJobSubmitResult {
            provider_job_id: job_id,
            initial_status: if immediate_url.is_some() { "done".into() } else { "queued".into() },
            immediate_video_url: immediate_url,
        })
    }

    async fn submit_image_to_video(
        &self,
        image_path: &Path,
        motion_prompt: &str,
        aspect_ratio: &str,
        duration_s: u32,
    ) -> BgResult<VideoJobSubmitResult> {
        if self.base_url.trim().is_empty() {
            return Err(BgError::Provider(
                "Endpoint Base URL untuk AI Video provider belum diisi".into(),
            ));
        }
        let key = self.api_key()?;
        let img_bytes = std::fs::read(image_path)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(img_bytes);
        let url = format!("{}/videos/image-to-video", self.base_url.trim_end_matches('/'));
        let clamped_dur = duration_s.min(self.max_duration_s).max(4);
        let body = json!({
            "model": self.model,
            "image_base64": b64,
            "prompt": motion_prompt,
            "aspect_ratio": aspect_ratio,
            "duration": clamped_dur
        });

        let resp = self.client.post(&url).bearer_auth(key).json(&body).send().await?;
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            return Err(BgError::Provider(format!("AI Image-to-Video HTTP {code}")));
        }
        let val: Value = resp.json().await?;
        let job_id = val["id"]
            .as_str()
            .or_else(|| val["job_id"].as_str())
            .unwrap_or("")
            .to_string();
        let immediate_url = val["video_url"]
            .as_str()
            .or_else(|| val["data"][0]["url"].as_str())
            .map(String::from);

        Ok(VideoJobSubmitResult {
            provider_job_id: job_id,
            initial_status: if immediate_url.is_some() { "done".into() } else { "queued".into() },
            immediate_video_url: immediate_url,
        })
    }

    async fn poll_job(&self, provider_job_id: &str) -> BgResult<VideoJobPollResult> {
        let key = self.api_key()?;
        let url = format!(
            "{}/videos/generations/{}",
            self.base_url.trim_end_matches('/'),
            provider_job_id
        );
        let resp = self.client.get(&url).bearer_auth(key).send().await?;
        if !resp.status().is_success() {
            return Err(BgError::Provider(format!(
                "Poll status gagal HTTP {}",
                resp.status().as_u16()
            )));
        }
        let val: Value = resp.json().await?;
        let st = val["status"].as_str().unwrap_or("running").to_ascii_lowercase();
        let video_url = val["video_url"]
            .as_str()
            .or_else(|| val["output"][0].as_str())
            .map(String::from);
        let mapped = match st.as_str() {
            "succeeded" | "completed" | "done" => "done",
            "failed" | "error" | "cancelled" => "failed",
            _ => "running",
        };
        Ok(VideoJobPollResult {
            status: mapped.into(),
            progress: val["progress"].as_f64().unwrap_or(50.0) as f32,
            video_url,
            error: val["error"].as_str().map(String::from),
        })
    }
}
