use async_trait::async_trait;
use std::path::Path;

use crate::background_generator::models::StockSearchResult;
use crate::background_generator::BgResult;

#[derive(Debug, Clone)]
pub struct ProviderCapabilities {
    pub max_duration_s: u32,
    pub supported_ratios: Vec<String>,
    pub supported_resolutions: Vec<String>,
    pub supports_image_to_video: bool,
    pub supports_text_to_video: bool,
}

#[derive(Debug, Clone)]
pub struct VideoJobSubmitResult {
    pub provider_job_id: String,
    pub initial_status: String,
    pub immediate_video_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VideoJobPollResult {
    pub status: String, // "queued" | "running" | "done" | "failed"
    pub progress: f32,
    pub video_url: Option<String>,
    pub error: Option<String>,
}

#[async_trait]
pub trait StockVideoProvider: Send + Sync {
    fn name(&self) -> &str;
    async fn search(
        &self,
        query: &str,
        orientation: &str,
        min_duration_s: u32,
        per_page: usize,
    ) -> BgResult<Vec<StockSearchResult>>;
}

#[async_trait]
pub trait AiImageProvider: Send + Sync {
    fn name(&self) -> &str;
    async fn generate_image(
        &self,
        prompt: &str,
        aspect_ratio: &str,
        out_path: &Path,
    ) -> BgResult<Option<String>>;
}

#[async_trait]
pub trait AiVideoProvider: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    async fn submit_text_to_video(
        &self,
        prompt: &str,
        negative_prompt: &str,
        aspect_ratio: &str,
        duration_s: u32,
    ) -> BgResult<VideoJobSubmitResult>;
    async fn submit_image_to_video(
        &self,
        image_path: &Path,
        motion_prompt: &str,
        aspect_ratio: &str,
        duration_s: u32,
    ) -> BgResult<VideoJobSubmitResult>;
    async fn poll_job(&self, provider_job_id: &str) -> BgResult<VideoJobPollResult>;
}
