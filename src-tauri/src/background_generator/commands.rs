use std::sync::Arc;
use tauri::State;

use crate::background_generator::models::{
    BackgroundAsset, BackgroundGenerationJob, BackgroundPreset, BackgroundProject,
    BackgroundProjectBundle, BackgroundProviderSetting, GenerateBackgroundRequest,
    StockSearchResult,
};
use crate::background_generator::repository::BgRepository;
use crate::background_generator::service::{BackgroundGeneratorService, BgProgressState};
use serde_json::Value;

#[tauri::command]
pub async fn bg_generate(
    bg: State<'_, Arc<BackgroundGeneratorService>>,
    req: GenerateBackgroundRequest,
) -> Result<BackgroundProjectBundle, String> {
    bg.generate_background(req).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_get_progress(bg: State<Arc<BackgroundGeneratorService>>) -> BgProgressState {
    bg.get_progress()
}

#[tauri::command]
pub fn bg_cancel(bg: State<Arc<BackgroundGeneratorService>>) {
    bg.cancel();
}

#[tauri::command]
pub async fn bg_search_stock(
    bg: State<'_, Arc<BackgroundGeneratorService>>,
    query: String,
    provider: Option<String>,
    aspect_ratio: String,
    min_duration_s: Option<u32>,
) -> Result<Vec<StockSearchResult>, String> {
    bg.search_stock(&query, provider.as_deref(), &aspect_ratio, min_duration_s.unwrap_or(4))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn bg_download_stock(
    bg: State<'_, Arc<BackgroundGeneratorService>>,
    item: StockSearchResult,
    bg_project_id: Option<String>,
) -> Result<BackgroundAsset, String> {
    bg.download_stock_asset(item, bg_project_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_list_projects(
    bg: State<Arc<BackgroundGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<BackgroundProject>, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::list_projects(&conn, limit.unwrap_or(40)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_get_project(
    bg: State<Arc<BackgroundGeneratorService>>,
    project_id: String,
) -> Result<BackgroundProjectBundle, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::get_project_bundle(&conn, &project_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_list_assets(
    bg: State<Arc<BackgroundGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<BackgroundAsset>, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::list_assets(&conn, None, limit.unwrap_or(60)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_delete_asset(
    bg: State<Arc<BackgroundGeneratorService>>,
    asset_id: String,
) -> Result<(), String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::delete_asset_if_unused(&conn, &asset_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_list_jobs(
    bg: State<Arc<BackgroundGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<BackgroundGenerationJob>, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::list_jobs(&conn, None, limit.unwrap_or(40)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_list_presets(
    bg: State<Arc<BackgroundGeneratorService>>,
) -> Result<Vec<BackgroundPreset>, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::list_presets(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_create_preset(
    bg: State<Arc<BackgroundGeneratorService>>,
    name: String,
    category: String,
    prompt_template: String,
    settings: Value,
) -> Result<BackgroundPreset, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::create_preset(&conn, &name, &category, &prompt_template, settings)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_list_providers(
    bg: State<Arc<BackgroundGeneratorService>>,
) -> Result<Vec<BackgroundProviderSetting>, String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::list_providers(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_update_provider(
    bg: State<Arc<BackgroundGeneratorService>>,
    provider_name: String,
    enabled: bool,
    configuration: Value,
) -> Result<(), String> {
    let conn = bg.db().map_err(|e| e.to_string())?;
    BgRepository::update_provider(&conn, &provider_name, enabled, configuration)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_save_provider_key(
    bg: State<Arc<BackgroundGeneratorService>>,
    provider_name: String,
    api_key: String,
) -> Result<(), String> {
    bg.save_provider_key(&provider_name, &api_key).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bg_attach_to_quote(
    bg: State<Arc<BackgroundGeneratorService>>,
    asset_id: String,
    quote_project_id: String,
) -> Result<String, String> {
    bg.attach_asset_to_quote(&asset_id, &quote_project_id)
        .map_err(|e| e.to_string())
}
