#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::{hash_map::RandomState, VecDeque};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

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

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut ch) = guard.take() {
                let _ = ch.kill();
            }
        }
    }
}

fn gen_token() -> String {
    let mut out = String::with_capacity(48);
    for i in 0..3u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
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

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let st = spawn_backend(app.handle());
            app.manage(st);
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
            app_relaunch,
            install_update,
        ])
        .build(tauri::generate_context!())
        .expect("gagal membangun aplikasi Tauri AryoClip");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                if let Ok(mut guard) = st.child.lock() {
                    if let Some(mut ch) = guard.take() {
                        let _ = ch.kill();
                    }
                }
            }
        }
    });
}
