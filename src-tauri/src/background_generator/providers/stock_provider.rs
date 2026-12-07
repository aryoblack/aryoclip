use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use crate::background_generator::models::StockSearchResult;
use crate::background_generator::providers::traits::StockVideoProvider;
use crate::background_generator::{BgError, BgResult};
use crate::quote::visual_service::VisualAssetService;

pub struct PexelsStockProvider {
    client: reqwest::Client,
    base_url: String,
}

impl PexelsStockProvider {
    pub fn new(base_url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
            base_url: base_url
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://api.pexels.com/videos".into()),
        }
    }
}

#[async_trait]
impl StockVideoProvider for PexelsStockProvider {
    fn name(&self) -> &str {
        "pexels"
    }

    async fn search(
        &self,
        query: &str,
        orientation: &str,
        min_duration_s: u32,
        per_page: usize,
    ) -> BgResult<Vec<StockSearchResult>> {
        let key = VisualAssetService::read_provider_key("pexels")
            .ok_or_else(|| BgError::Provider("API key Pexels belum dikonfigurasi di Pengaturan".into()))?;
        let url = format!("{}/search", self.base_url.trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .header("Authorization", key)
            .query(&[
                ("query", query),
                ("orientation", orientation),
                ("per_page", &per_page.clamp(1, 20).to_string()),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(BgError::Provider(format!(
                "Pexels API HTTP {}",
                resp.status().as_u16()
            )));
        }

        let body: Value = resp.json().await?;
        let mut results = Vec::new();
        for v in body["videos"].as_array().into_iter().flatten() {
            let dur = v["duration"].as_f64().unwrap_or(0.0);
            if min_duration_s > 0 && dur > 0.0 && dur + 1.0 < min_duration_s as f64 {
                // Keep if close or skip very short clips (< 3s)
                if dur < 3.0 {
                    continue;
                }
            }
            let files = v["video_files"].as_array();
            let chosen = files.and_then(|arr| {
                arr.iter()
                    .filter(|f| f["link"].as_str().is_some())
                    .max_by_key(|f| {
                        let w = f["width"].as_u64().unwrap_or(0);
                        let h = f["height"].as_u64().unwrap_or(0);
                        let score_res = if w <= 1920 && h <= 1920 { w * h } else { (w * h) / 2 };
                        score_res
                    })
            });
            let Some(file) = chosen else { continue };
            let video_url = file["link"].as_str().unwrap_or("").to_string();
            if video_url.is_empty() {
                continue;
            }
            let author = v["user"]["name"].as_str().unwrap_or("Pexels Creator").to_string();
            let page_url = v["url"].as_str().unwrap_or("").to_string();
            results.push(StockSearchResult {
                id: format!("pexels_{}", v["id"].as_u64().unwrap_or(0)),
                provider: "pexels".into(),
                title: format!("{} — {author}", query.trim()),
                preview_image_url: v["image"].as_str().unwrap_or("").to_string(),
                video_url,
                width: file["width"].as_u64().unwrap_or(1080) as u32,
                height: file["height"].as_u64().unwrap_or(1920) as u32,
                duration_s: dur,
                author: author.clone(),
                license: "Pexels Free License (periksa hak komersial & merek sebelum publikasi)".into(),
                attribution: format!("Video oleh {author} dari Pexels ({page_url})"),
                source_page_url: page_url,
            });
        }
        Ok(results)
    }
}

pub struct PixabayStockProvider {
    client: reqwest::Client,
    base_url: String,
}

impl PixabayStockProvider {
    pub fn new(base_url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
            base_url: base_url
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://pixabay.com/api/videos/".into()),
        }
    }
}

#[async_trait]
impl StockVideoProvider for PixabayStockProvider {
    fn name(&self) -> &str {
        "pixabay"
    }

    async fn search(
        &self,
        query: &str,
        _orientation: &str,
        min_duration_s: u32,
        per_page: usize,
    ) -> BgResult<Vec<StockSearchResult>> {
        let key = VisualAssetService::read_provider_key("pixabay")
            .ok_or_else(|| BgError::Provider("API key Pixabay belum dikonfigurasi di Pengaturan".into()))?;
        let resp = self
            .client
            .get(&self.base_url)
            .query(&[
                ("key", key.as_str()),
                ("q", query),
                ("per_page", &per_page.clamp(3, 20).to_string()),
                ("safesearch", "true"),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(BgError::Provider(format!(
                "Pixabay API HTTP {}",
                resp.status().as_u16()
            )));
        }

        let body: Value = resp.json().await?;
        let mut results = Vec::new();
        for hit in body["hits"].as_array().into_iter().flatten() {
            let dur = hit["duration"].as_f64().unwrap_or(0.0);
            if min_duration_s > 0 && dur > 0.0 && dur < 3.0 {
                continue;
            }
            let videos = &hit["videos"];
            let chosen = ["large", "medium", "small"]
                .iter()
                .find_map(|sz| videos.get(*sz).filter(|v| !v["url"].as_str().unwrap_or("").is_empty()));
            let Some(vfile) = chosen else { continue };
            let video_url = vfile["url"].as_str().unwrap_or("").to_string();
            let author = hit["user"].as_str().unwrap_or("Pixabay Creator").to_string();
            let page_url = hit["pageURL"].as_str().unwrap_or("").to_string();
            let thumb = hit["picture_id"]
                .as_str()
                .map(|pid| format!("https://i.vimeocdn.com/video/{pid}_640x360.jpg"))
                .unwrap_or_default();
            results.push(StockSearchResult {
                id: format!("pixabay_{}", hit["id"].as_u64().unwrap_or(0)),
                provider: "pixabay".into(),
                title: hit["tags"].as_str().unwrap_or(query).to_string(),
                preview_image_url: thumb,
                video_url,
                width: vfile["width"].as_u64().unwrap_or(1280) as u32,
                height: vfile["height"].as_u64().unwrap_or(720) as u32,
                duration_s: dur,
                author: author.clone(),
                license: "Pixabay Content License (periksa pembatasan merek/identitas)".into(),
                attribution: format!("Video oleh {author} dari Pixabay ({page_url})"),
                source_page_url: page_url,
            });
        }
        Ok(results)
    }
}

pub async fn download_stock_video(url: &str, out_path: &Path) -> BgResult<u64> {
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?;
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(BgError::Provider(format!(
            "Gagal mengunduh stock footage (HTTP {})",
            resp.status().as_u16()
        )));
    }
    let bytes = resp.bytes().await?;
    if bytes.is_empty() {
        return Err(BgError::Media("File unduhan stock footage kosong".into()));
    }
    std::fs::write(out_path, &bytes)?;
    Ok(bytes.len() as u64)
}
