use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::background_generator::providers::traits::AiImageProvider;
use crate::background_generator::BgResult;
use crate::thumbnail::ai_provider::read_provider_api_key;

pub struct OpenAiCompatImageProvider {
    client: reqwest::Client,
}

impl OpenAiCompatImageProvider {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
        }
    }
}

#[async_trait]
impl AiImageProvider for OpenAiCompatImageProvider {
    fn name(&self) -> &str {
        "openai_image"
    }

    async fn generate_image(
        &self,
        prompt: &str,
        aspect_ratio: &str,
        out_path: &Path,
    ) -> BgResult<Option<String>> {
        let Some(api_key) = read_provider_api_key("openai") else {
            return Ok(None);
        };
        let size = match aspect_ratio {
            "16:9" => "1792x1024",
            "1:1" => "1024x1024",
            _ => "1024x1792",
        };

        let body = json!({
            "model": "dall-e-3",
            "prompt": format!("{prompt}. Strictly NO text, NO letters, NO watermark, NO logo."),
            "n": 1,
            "size": size,
            "response_format": "b64_json"
        });

        let resp = match self
            .client
            .post("https://api.openai.com/v1/images/generations")
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => return Ok(None),
        };

        if !resp.status().is_success() {
            return Ok(None);
        }

        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };

        if let Some(b64) = json_val["data"][0]["b64_json"].as_str() {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(out_path, bytes)?;
                return Ok(Some(out_path.to_string_lossy().to_string()));
            }
        }
        Ok(None)
    }
}
