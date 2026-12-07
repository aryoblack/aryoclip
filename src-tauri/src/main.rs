#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use aryoclip_lib::background_generator::service::BackgroundGeneratorService;
use aryoclip_lib::publisher::account_manager::SocialAccountSummary;
use aryoclip_lib::publisher::background_scheduler::ServiceStatus;
use aryoclip_lib::publisher::facebook_adapter::FacebookAdapter;
use aryoclip_lib::publisher::oauth_manager::{OAuthAppConfig, OAuthStartResponse};
use aryoclip_lib::publisher::provider_traits::{AccountCapability, CreatorInfo};
use aryoclip_lib::publisher::publish_queue::{CreatePublishJobInput, PublishJobWithTargets};
use aryoclip_lib::publisher::publisher_manager::{parse_platform, PublisherManager};
use aryoclip_lib::publisher::status_monitor::{PublishLogEntry, PublisherOverview};
use aryoclip_lib::quote::job_manager::QuoteGeneratorService;
use aryoclip_lib::quote::models::{
    BatchGenerationResult, QuoteAsset, QuoteDashboardSummary, QuoteGenerationHistoryEntry,
    QuoteGenerationInput, QuoteItem, QuoteProject, QuoteProjectBundle, QuoteRenderJob,
    QuoteRenderLog, QuoteScene, QuoteStoryboard, QuoteTemplate, QuoteVoiceProfile,
};
use aryoclip_lib::quote::visual_service::VisualAssetService;
use aryoclip_lib::thumbnail::manager::{LivePreviewResponse, ThumbnailManager};
use aryoclip_lib::thumbnail::models::{
    CandidateFrame, ClipContext, DesignConfig, ExportOptions, ExportResult,
    GenerateThumbnailRequest, GenerationProgress, PresetSummary, ThumbnailAsset, ThumbnailProject,
    ThumbnailProjectBundle, ThumbnailTemplate, ThumbnailVariation,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_dialog::DialogExt;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const BLOCKED_EXTS: &[&str] = &[
    ".exe", ".msi", ".bat", ".cmd", ".ps1", ".vbs", ".js", ".jse", ".wsf", ".scr", ".com", ".cpl", ".hta",
];

#[derive(Clone, Serialize)]
struct BackendInfo {
    url: String,
    token: String,
}

struct AppState {
    info: BackendInfo,
    child: Arc<Mutex<Option<Child>>>,
    logs: Arc<Mutex<VecDeque<String>>>,
    data_dir: PathBuf,
}

fn terminate_child(mut ch: Child) {
    #[cfg(windows)]
    {
        let pid = ch.id();
        let mut kill_tree = Command::new("taskkill");
        kill_tree
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = kill_tree.status();
    }
    let _ = ch.kill();
    let _ = ch.wait();
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(ch) = guard.take() {
                terminate_child(ch);
            }
        }
    }
}

fn gen_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let mut out = String::with_capacity(48);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(18765)
}

fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let primary = base.join("AryoClip");
    let legacy = base.join("Klipku");
    if !primary.exists() && legacy.exists() {
        legacy
    } else {
        primary
    }
}

fn default_output_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Videos").join("AryoClip"))
        .unwrap_or_else(|| PathBuf::from("AryoClip-Output"))
}

fn resolve_engine_dir(app: &AppHandle) -> PathBuf {
    if let Ok(res) = app.path().resource_dir() {
        let cand = res.join("engine");
        if cand.join("python").join("python.exe").is_file() {
            return cand;
        }
    }
    // Dev fallback: workspace/engine
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("engine").join("python").join("python.exe").is_file() {
        return cwd.join("engine");
    }
    if let Some(parent) = cwd.parent() {
        if parent.join("engine").join("python").join("python.exe").is_file() {
            return parent.join("engine");
        }
    }
    cwd.join("engine")
}

fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
    if let Ok(mut q) = logs.lock() {
        if q.len() >= 250 {
            q.pop_front();
        }
        q.push_back(line);
    }
}

fn spawn_backend(app: &AppHandle) -> AppState {
    let engine = resolve_engine_dir(app);
    let data_dir = app_data_dir();
    let out_dir = default_output_dir();
    let _ = fs::create_dir_all(&data_dir);
    let _ = fs::create_dir_all(&out_dir);

    let port = free_port();
    let token = gen_token();
    let py = engine.join("python").join("python.exe");
    let srv = engine.join("backend").join("server.py");
    let shell_ver = app.package_info().version.to_string();

    let logs = Arc::new(Mutex::new(VecDeque::new()));
    let mut cmd = Command::new(&py);
    cmd.arg(&srv)
        .arg("--port")
        .arg(port.to_string())
        .env("ARYOCLIP_TOKEN", &token)
        .env("KLIPKU_TOKEN", &token)
        .env("ARYOCLIP_ENGINE", &engine)
        .env("KLIPKU_ENGINE", &engine)
        .env("ARYOCLIP_DATA", &data_dir)
        .env("KLIPKU_DATA", &data_dir)
        .env("ARYOCLIP_OUTPUT", &out_dir)
        .env("KLIPKU_OUTPUT", &out_dir)
        .env("ARYOCLIP_SHELL_VERSION", &shell_ver)
        .env("KLIPKU_SHELL_VERSION", &shell_ver)
        .env("PYTHONUTF8", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child_opt = match cmd.spawn() {
        Ok(mut ch) => {
            if let Some(out) = ch.stdout.take() {
                let l = Arc::clone(&logs);
                std::thread::spawn(move || {
                    for line in BufReader::new(out).lines().map_while(Result::ok) {
                        push_log(&l, line);
                    }
                });
            }
            if let Some(err) = ch.stderr.take() {
                let l = Arc::clone(&logs);
                std::thread::spawn(move || {
                    for line in BufReader::new(err).lines().map_while(Result::ok) {
                        push_log(&l, line);
                    }
                });
            }
            Some(ch)
        }
        Err(e) => {
            push_log(&logs, format!("Gagal menjalankan backend Python: {e}"));
            None
        }
    };

    AppState {
        info: BackendInfo {
            url: format!("http://127.0.0.1:{port}"),
            token,
        },
        child: Arc::new(Mutex::new(child_opt)),
        logs,
        data_dir,
    }
}

#[tauri::command]
fn backend_info(state: State<AppState>) -> BackendInfo {
    state.info.clone()
}

#[tauri::command]
fn backend_log(state: State<AppState>) -> String {
    state
        .logs
        .lock()
        .map(|q| q.iter().cloned().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.is_dir() {
        return Err("Hanya folder yang dapat dibuka".into());
    }
    Command::new("explorer.exe")
        .arg(p)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn show_item(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    let lower = path.to_lowercase();
    if BLOCKED_EXTS.iter().any(|ext| lower.ends_with(ext)) {
        return Err("Jenis file ini diblokir demi keamanan".into());
    }
    if !p.exists() {
        return Err("File tidak ditemukan".into());
    }
    Command::new("explorer.exe")
        .arg(format!("/select,{}", p.display()))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("URL harus http:// atau https://".into());
    }
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn pick_video(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("Video", &["mp4", "mov", "mkv", "webm", "m4v", "avi"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
async fn pick_image(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("Gambar", &["png", "jpg", "jpeg", "webp"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
async fn pick_audio(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("Audio", &["mp3", "wav", "m4a", "aac", "ogg"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn app_relaunch(app: AppHandle) {
    app.restart();
}

#[tauri::command]
fn install_update(app: AppHandle, state: State<AppState>, path: String) -> Result<(), String> {
    let updates_dir = fs::canonicalize(state.data_dir.join("updates")).map_err(|e| e.to_string())?;
    let target = fs::canonicalize(&path).map_err(|e| e.to_string())?;
    if !target.starts_with(&updates_dir) || !path.to_lowercase().ends_with(".exe") {
        return Err("Path installer tidak valid".into());
    }
    Command::new(&target).spawn().map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn pub_overview(pm: State<Arc<PublisherManager>>) -> Result<PublisherOverview, String> {
    pm.overview().map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_list_accounts(pm: State<Arc<PublisherManager>>) -> Result<Vec<SocialAccountSummary>, String> {
    pm.list_accounts().map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_disconnect_account(pm: State<Arc<PublisherManager>>, account_id: String) -> Result<(), String> {
    pm.disconnect_account(&account_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_get_oauth_config(pm: State<Arc<PublisherManager>>, platform: String) -> Result<OAuthAppConfig, String> {
    let plat = parse_platform(&platform).map_err(|e| e.to_string())?;
    pm.get_oauth_app_config(plat).map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_save_oauth_credentials(
    pm: State<Arc<PublisherManager>>,
    platform: String,
    client_id: String,
    client_secret: Option<String>,
) -> Result<(), String> {
    let plat = parse_platform(&platform).map_err(|e| e.to_string())?;
    pm.save_oauth_app_credentials(plat, &client_id, client_secret.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pub_start_oauth(pm: State<'_, Arc<PublisherManager>>, platform: String) -> Result<OAuthStartResponse, String> {
    let plat = parse_platform(&platform).map_err(|e| e.to_string())?;
    pm.start_oauth_flow(plat).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pub_fetch_tiktok_creator_info(
    pm: State<'_, Arc<PublisherManager>>,
    account_id: String,
) -> Result<CreatorInfo, String> {
    pm.fetch_tiktok_creator_info(&account_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_create_job(
    pm: State<Arc<PublisherManager>>,
    input: CreatePublishJobInput,
) -> Result<PublishJobWithTargets, String> {
    pm.create_job(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_list_jobs(pm: State<Arc<PublisherManager>>, limit: Option<usize>) -> Result<Vec<PublishJobWithTargets>, String> {
    pm.list_jobs(limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_target_action(
    pm: State<Arc<PublisherManager>>,
    target_id: String,
    action: String,
) -> Result<(), String> {
    pm.target_action(&target_id, &action).map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_list_logs(
    pm: State<Arc<PublisherManager>>,
    job_id: Option<String>,
    target_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<PublishLogEntry>, String> {
    pm.logs(job_id.as_deref(), target_id.as_deref(), limit.unwrap_or(100))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_get_settings(pm: State<Arc<PublisherManager>>) -> Result<HashMap<String, serde_json::Value>, String> {
    pm.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_update_setting(
    pm: State<Arc<PublisherManager>>,
    key: String,
    value: serde_json::Value,
) -> Result<(), String> {
    pm.update_setting(&key, value).map_err(|e| e.to_string())
}

#[tauri::command]
async fn pub_service_status(pm: State<'_, Arc<PublisherManager>>) -> Result<ServiceStatus, String> {
    Ok(pm.service_status().await)
}

#[tauri::command]
async fn pub_start_service(pm: State<'_, Arc<PublisherManager>>) -> Result<ServiceStatus, String> {
    pm.start_service().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pub_stop_service(pm: State<'_, Arc<PublisherManager>>) -> Result<ServiceStatus, String> {
    pm.stop_service().await.map_err(|e| e.to_string())
}

#[tauri::command]
fn pub_facebook_personal_capability() -> AccountCapability {
    FacebookAdapter::personal_profile_capability()
}

#[tauri::command]
fn thumb_list_presets(tm: State<Arc<ThumbnailManager>>) -> Vec<PresetSummary> {
    tm.list_presets()
}

#[tauri::command]
fn thumb_list_fonts(tm: State<Arc<ThumbnailManager>>) -> Vec<String> {
    tm.list_fonts()
}

#[tauri::command]
fn thumb_list_clips(
    tm: State<Arc<ThumbnailManager>>,
    limit: Option<usize>,
) -> Result<Vec<ClipContext>, String> {
    tm.list_clips(limit.unwrap_or(60)).map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_get_clip_context(
    tm: State<Arc<ThumbnailManager>>,
    video_id: String,
) -> Result<ClipContext, String> {
    tm.get_clip_context(&video_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_start_generate(
    tm: State<'_, Arc<ThumbnailManager>>,
    req: GenerateThumbnailRequest,
) -> Result<GenerationProgress, String> {
    tm.start_generation_async(req).map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_get_progress(tm: State<Arc<ThumbnailManager>>) -> GenerationProgress {
    tm.get_progress()
}

#[tauri::command]
fn thumb_cancel_generate(tm: State<Arc<ThumbnailManager>>) {
    tm.cancel_generation();
}

#[tauri::command]
fn thumb_list_projects(
    tm: State<Arc<ThumbnailManager>>,
    limit: Option<usize>,
) -> Result<Vec<ThumbnailProject>, String> {
    tm.list_projects(limit.unwrap_or(40)).map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_get_project(
    tm: State<Arc<ThumbnailManager>>,
    project_id: String,
) -> Result<ThumbnailProjectBundle, String> {
    tm.get_project_bundle(&project_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_get_latest_for_video(
    tm: State<Arc<ThumbnailManager>>,
    video_id: String,
) -> Result<Option<ThumbnailProjectBundle>, String> {
    tm.get_latest_project_for_video(&video_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_rename_project(
    tm: State<Arc<ThumbnailManager>>,
    project_id: String,
    title: String,
) -> Result<(), String> {
    tm.rename_project(&project_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_render_preview(
    tm: State<'_, Arc<ThumbnailManager>>,
    config: DesignConfig,
    preview_width: Option<u32>,
) -> Result<LivePreviewResponse, String> {
    let mgr = Arc::clone(&tm);
    tokio::task::spawn_blocking(move || mgr.render_preview_design(&config, preview_width))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_save_variation(
    tm: State<'_, Arc<ThumbnailManager>>,
    variation_id: String,
    config: DesignConfig,
    select_variation: Option<bool>,
    sync_to_clip: Option<bool>,
) -> Result<ThumbnailVariation, String> {
    let mgr = Arc::clone(&tm);
    let sel = select_variation.unwrap_or(true);
    let sync = sync_to_clip.unwrap_or(true);
    tokio::task::spawn_blocking(move || mgr.save_variation_design(&variation_id, config, sel, sync))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_select_variation(
    tm: State<Arc<ThumbnailManager>>,
    variation_id: String,
) -> Result<(), String> {
    tm.select_variation(&variation_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_add_asset(
    tm: State<'_, Arc<ThumbnailManager>>,
    project_id: String,
    asset_type: String,
    file_path: String,
) -> Result<ThumbnailAsset, String> {
    let mgr = Arc::clone(&tm);
    tokio::task::spawn_blocking(move || mgr.add_project_asset(&project_id, &asset_type, &file_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_extract_frame(
    tm: State<'_, Arc<ThumbnailManager>>,
    project_id: String,
    timestamp_s: f64,
) -> Result<CandidateFrame, String> {
    let mgr = Arc::clone(&tm);
    tokio::task::spawn_blocking(move || mgr.extract_custom_frame(&project_id, timestamp_s))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_generate_headlines(
    tm: State<'_, Arc<ThumbnailManager>>,
    video_id: String,
    niche: String,
    hint: Option<String>,
) -> Result<Vec<String>, String> {
    tm.generate_headlines_for_video(&video_id, &niche, hint)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_list_templates(
    tm: State<Arc<ThumbnailManager>>,
    niche: Option<String>,
) -> Result<Vec<ThumbnailTemplate>, String> {
    tm.list_templates(niche.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn thumb_save_template(
    tm: State<Arc<ThumbnailManager>>,
    name: String,
    niche: String,
    config: DesignConfig,
) -> Result<ThumbnailTemplate, String> {
    tm.save_custom_template(&name, &niche, config)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumb_export(
    tm: State<'_, Arc<ThumbnailManager>>,
    opts: ExportOptions,
) -> Result<ExportResult, String> {
    let mgr = Arc::clone(&tm);
    let out_dir = default_output_dir();
    tokio::task::spawn_blocking(move || mgr.export_variation(opts, &out_dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_save_thumbnail(app: AppHandle, default_name: String, format: String) -> Option<String> {
    let ext = if format.trim().eq_ignore_ascii_case("png") {
        "png"
    } else {
        "jpg"
    };
    app.dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter("Thumbnail Image", &[ext])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn quote_dashboard(qs: State<Arc<QuoteGeneratorService>>) -> Result<QuoteDashboardSummary, String> {
    qs.dashboard_summary().map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_create_project(
    qs: State<Arc<QuoteGeneratorService>>,
    input: QuoteGenerationInput,
) -> Result<QuoteProject, String> {
    qs.create_project(&input).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_projects(
    qs: State<Arc<QuoteGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<QuoteProject>, String> {
    qs.list_projects(limit.unwrap_or(50)).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_get_project(
    qs: State<Arc<QuoteGeneratorService>>,
    project_id: String,
) -> Result<QuoteProjectBundle, String> {
    qs.get_project_bundle(&project_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_delete_project(
    qs: State<Arc<QuoteGeneratorService>>,
    project_id: String,
) -> Result<(), String> {
    qs.delete_project(&project_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_generate_quotes(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    project_id: String,
    count: Option<usize>,
) -> Result<QuoteProjectBundle, String> {
    qs.generate_quotes_for_project(&project_id, count.unwrap_or(3), None)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_update_item(
    qs: State<Arc<QuoteGeneratorService>>,
    item: QuoteItem,
) -> Result<QuoteItem, String> {
    qs.update_quote_item(&item).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_select_item(
    qs: State<Arc<QuoteGeneratorService>>,
    project_id: String,
    item_id: String,
) -> Result<QuoteProjectBundle, String> {
    qs.select_quote_item(&project_id, &item_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_regenerate_storyboard(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    project_id: String,
) -> Result<QuoteStoryboard, String> {
    qs.ensure_and_regenerate_storyboard(&project_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_update_scene(
    qs: State<Arc<QuoteGeneratorService>>,
    scene: QuoteScene,
) -> Result<QuoteScene, String> {
    qs.update_scene(&scene).map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_start_render(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    project_id: String,
) -> Result<QuoteRenderJob, String> {
    qs.enqueue_render_job(&project_id, None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_start_batch(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    input: QuoteGenerationInput,
) -> Result<BatchGenerationResult, String> {
    qs.start_batch_generation(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_jobs(
    qs: State<Arc<QuoteGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<QuoteRenderJob>, String> {
    qs.list_jobs(limit.unwrap_or(60)).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_cancel_job(
    qs: State<Arc<QuoteGeneratorService>>,
    job_id: String,
) -> Result<QuoteRenderJob, String> {
    qs.cancel_job(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_retry_job(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    job_id: String,
) -> Result<QuoteRenderJob, String> {
    qs.retry_job(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_job_logs(
    qs: State<Arc<QuoteGeneratorService>>,
    job_id: String,
) -> Result<Vec<QuoteRenderLog>, String> {
    qs.list_job_logs(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_templates(
    qs: State<Arc<QuoteGeneratorService>>,
    category: Option<String>,
) -> Result<Vec<QuoteTemplate>, String> {
    qs.list_templates(category.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_create_template(
    qs: State<Arc<QuoteGeneratorService>>,
    template: QuoteTemplate,
) -> Result<QuoteTemplate, String> {
    qs.create_template(&template).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_update_template(
    qs: State<Arc<QuoteGeneratorService>>,
    template: QuoteTemplate,
) -> Result<QuoteTemplate, String> {
    qs.update_template(&template).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_duplicate_template(
    qs: State<Arc<QuoteGeneratorService>>,
    id: String,
    new_name: Option<String>,
) -> Result<QuoteTemplate, String> {
    qs.duplicate_template(&id, new_name.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_delete_template(
    qs: State<Arc<QuoteGeneratorService>>,
    id: String,
) -> Result<(), String> {
    qs.delete_template(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_assets(
    qs: State<Arc<QuoteGeneratorService>>,
    filter: Option<String>,
) -> Result<Vec<QuoteAsset>, String> {
    qs.list_assets(filter.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_import_visual(
    qs: State<Arc<QuoteGeneratorService>>,
    file_path: String,
    category: Option<String>,
    license_info: Option<String>,
) -> Result<QuoteAsset, String> {
    qs.import_visual(
        &file_path,
        category.as_deref().unwrap_or("general"),
        license_info.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_generate_niche_video(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    niche: String,
    visual_style: String,
    video_ratio: String,
    duration_s: Option<u32>,
) -> Result<QuoteAsset, String> {
    let svc = Arc::clone(&qs);
    tokio::task::spawn_blocking(move || {
        svc.generate_niche_video_asset(
            &niche,
            &visual_style,
            &video_ratio,
            duration_s.unwrap_or(10),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_import_music(
    qs: State<Arc<QuoteGeneratorService>>,
    file_path: String,
    category: Option<String>,
    license_info: Option<String>,
) -> Result<QuoteAsset, String> {
    qs.import_music(
        &file_path,
        category.as_deref().unwrap_or("Emotional"),
        license_info.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_delete_asset(
    qs: State<Arc<QuoteGeneratorService>>,
    id: String,
) -> Result<(), String> {
    qs.delete_asset(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_save_stock_key(provider: String, api_key: String) -> Result<(), String> {
    VisualAssetService::save_provider_key(&provider, &api_key).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_voice_profiles(
    qs: State<Arc<QuoteGeneratorService>>,
) -> Result<Vec<QuoteVoiceProfile>, String> {
    qs.list_voice_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_create_voice_profile(
    qs: State<Arc<QuoteGeneratorService>>,
    profile: QuoteVoiceProfile,
) -> Result<QuoteVoiceProfile, String> {
    qs.create_voice_profile(profile).map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_delete_voice_profile(
    qs: State<Arc<QuoteGeneratorService>>,
    id: String,
) -> Result<(), String> {
    qs.delete_voice_profile(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_preview_voice(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    text: String,
    voice_preset: String,
    speed: Option<f32>,
    pitch: Option<i32>,
) -> Result<String, String> {
    qs.preview_voice(
        &text,
        &voice_preset,
        speed.unwrap_or(1.0),
        pitch.unwrap_or(0),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn quote_list_history(
    qs: State<Arc<QuoteGeneratorService>>,
    limit: Option<usize>,
) -> Result<Vec<QuoteGenerationHistoryEntry>, String> {
    qs.list_history(limit.unwrap_or(100))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn settings_get_media_api_status() -> Result<serde_json::Value, String> {
    let el = aryoclip_lib::thumbnail::ai_provider::read_provider_api_key("elevenlabs").is_some();
    let px = VisualAssetService::read_provider_key("pexels").is_some();
    Ok(serde_json::json!({
        "elevenlabs": el,
        "pexels": px,
    }))
}

#[tauri::command]
fn settings_save_media_api_key(provider: String, api_key: String) -> Result<(), String> {
    let p = provider.trim().to_ascii_lowercase();
    if p != "elevenlabs" && p != "pexels" {
        return Err(format!("Provider media '{provider}' tidak didukung"));
    }
    VisualAssetService::save_provider_key(&p, &api_key).map_err(|e| e.to_string())
}

#[tauri::command]
async fn quote_read_media_bytes(
    qs: State<'_, Arc<QuoteGeneratorService>>,
    file_path: String,
) -> Result<tauri::ipc::Response, String> {
    let raw = file_path.trim();
    if raw.is_empty() || raw.contains("..") || raw.contains('\0') {
        return Err("Path media tidak valid".into());
    }
    let path = PathBuf::from(raw);
    let canon = fs::canonicalize(&path).map_err(|e| format!("File tidak ditemukan: {e}"))?;
    let allow_out = fs::canonicalize(&qs.output_dir).ok();
    let allow_data = fs::canonicalize(&qs.data_dir).ok();
    let allowed = allow_out.as_ref().is_some_and(|d| canon.starts_with(d))
        || allow_data.as_ref().is_some_and(|d| canon.starts_with(d));
    if !allowed {
        return Err("Akses ditolak: file berada di luar direktori AryoClip".into());
    }
    let bytes = tokio::fs::read(&canon)
        .await
        .map_err(|e| format!("Gagal membaca file media: {e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let engine_dir = resolve_engine_dir(app.handle());
            let st = spawn_backend(app.handle());
            let pm = Arc::new(
                PublisherManager::new(st.data_dir.clone())
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?,
            );
            let tm = Arc::new(
                ThumbnailManager::new(st.data_dir.clone(), engine_dir.clone())
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?,
            );
            let bg = Arc::new(
                BackgroundGeneratorService::new(st.data_dir.clone(), engine_dir.clone())
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?,
            );
            let qs = Arc::new(
                QuoteGeneratorService::new(st.data_dir.clone(), engine_dir, default_output_dir())
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?,
            );
            app.manage(st);
            app.manage(pm);
            app.manage(tm);
            app.manage(bg);
            app.manage(qs);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            backend_info,
            backend_log,
            open_path,
            show_item,
            open_external,
            pick_video,
            pick_folder,
            pick_image,
            pick_audio,
            pick_save_thumbnail,
            app_relaunch,
            install_update,
            pub_overview,
            pub_list_accounts,
            pub_disconnect_account,
            pub_get_oauth_config,
            pub_save_oauth_credentials,
            pub_start_oauth,
            pub_fetch_tiktok_creator_info,
            pub_create_job,
            pub_list_jobs,
            pub_target_action,
            pub_list_logs,
            pub_get_settings,
            pub_update_setting,
            pub_service_status,
            pub_start_service,
            pub_stop_service,
            pub_facebook_personal_capability,
            thumb_list_presets,
            thumb_list_fonts,
            thumb_list_clips,
            thumb_get_clip_context,
            thumb_start_generate,
            thumb_get_progress,
            thumb_cancel_generate,
            thumb_list_projects,
            thumb_get_project,
            thumb_get_latest_for_video,
            thumb_rename_project,
            thumb_render_preview,
            thumb_save_variation,
            thumb_select_variation,
            thumb_add_asset,
            thumb_extract_frame,
            thumb_generate_headlines,
            thumb_list_templates,
            thumb_save_template,
            thumb_export,
            quote_dashboard,
            quote_create_project,
            quote_list_projects,
            quote_get_project,
            quote_delete_project,
            quote_generate_quotes,
            quote_update_item,
            quote_select_item,
            quote_regenerate_storyboard,
            quote_update_scene,
            quote_start_render,
            quote_start_batch,
            quote_list_jobs,
            quote_cancel_job,
            quote_retry_job,
            quote_list_job_logs,
            quote_list_templates,
            quote_create_template,
            quote_update_template,
            quote_duplicate_template,
            quote_delete_template,
            quote_list_assets,
            quote_import_visual,
            quote_generate_niche_video,
            quote_import_music,
            quote_delete_asset,
            quote_save_stock_key,
            quote_list_voice_profiles,
            quote_create_voice_profile,
            quote_delete_voice_profile,
            quote_preview_voice,
            quote_list_history,
            quote_read_media_bytes,
            aryoclip_lib::background_generator::commands::bg_generate,
            aryoclip_lib::background_generator::commands::bg_get_progress,
            aryoclip_lib::background_generator::commands::bg_cancel,
            aryoclip_lib::background_generator::commands::bg_search_stock,
            aryoclip_lib::background_generator::commands::bg_download_stock,
            aryoclip_lib::background_generator::commands::bg_list_projects,
            aryoclip_lib::background_generator::commands::bg_get_project,
            aryoclip_lib::background_generator::commands::bg_list_assets,
            aryoclip_lib::background_generator::commands::bg_delete_asset,
            aryoclip_lib::background_generator::commands::bg_list_jobs,
            aryoclip_lib::background_generator::commands::bg_list_presets,
            aryoclip_lib::background_generator::commands::bg_create_preset,
            aryoclip_lib::background_generator::commands::bg_list_providers,
            aryoclip_lib::background_generator::commands::bg_update_provider,
            aryoclip_lib::background_generator::commands::bg_save_provider_key,
            aryoclip_lib::background_generator::commands::bg_attach_to_quote,
            settings_get_media_api_status,
            settings_save_media_api_key,
        ])
        .build(tauri::generate_context!())
        .expect("gagal membangun aplikasi Tauri AryoClip");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                if let Ok(mut guard) = st.child.lock() {
                    if let Some(ch) = guard.take() {
                        terminate_child(ch);
                    }
                }
            }
        }
    });
}
