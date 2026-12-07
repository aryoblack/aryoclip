//! Independent background scheduler, authenticated local IPC, and OS startup integration.
//! Designed to run as a separate `aryoclip-worker` process outside the Tauri window lifecycle.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::publisher::credential_vault::{CredentialVault, OsKeyringVault};
use crate::publisher::facebook_adapter::DEFAULT_GRAPH_API_VERSION;
use crate::publisher::migrations::{open_db, run_migrations, seed_default_settings};
use crate::publisher::oauth_manager::generate_random_token;
use crate::publisher::provider_traits::CapabilityState;
use crate::publisher::publish_queue::claim_next_due_targets;
use crate::publisher::upload_worker::process_claimed_target;
use crate::publisher::{resolve_db_path, utc_now_iso, PublisherError, PublisherResult};

const IPC_SECRET_VAULT_KEY: &str = "aryoclip:worker:ipc_secret";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerStateFile {
    pub pid: u32,
    pub port: u16,
    pub started_at: String,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub installed: bool,
    pub running: bool,
    pub startup_enabled: bool,
    pub pid: Option<u32>,
    pub port: Option<u16>,
    pub started_at: Option<String>,
    pub worker_binary_path: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct IpcRequest {
    token: String,
    command: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct IpcResponse {
    ok: bool,
    message: String,
    pid: Option<u32>,
}

pub fn worker_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("publisher_worker.state.json")
}

pub fn resolve_worker_binary() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "aryoclip-worker.exe"
    } else {
        "aryoclip-worker"
    };
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn ensure_ipc_secret(vault: &dyn CredentialVault) -> PublisherResult<String> {
    if let Some(sec) = vault.get_secret(IPC_SECRET_VAULT_KEY)? {
        if !sec.is_empty() {
            return Ok(sec);
        }
    }
    let sec = generate_random_token(32);
    vault.set_secret(IPC_SECRET_VAULT_KEY, &sec)?;
    Ok(sec)
}

/// Runs the standalone background scheduler daemon until shutdown is requested.
pub async fn run_worker_daemon(data_dir: PathBuf) -> PublisherResult<()> {
    let db_path = resolve_db_path(&data_dir);
    let mut conn = open_db(&db_path)?;
    run_migrations(&mut conn)?;
    seed_default_settings(&conn)?;
    drop(conn);

    let vault: Arc<dyn CredentialVault> = Arc::new(OsKeyringVault::new());
    let ipc_secret = ensure_ipc_secret(vault.as_ref())?;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();

    let state = WorkerStateFile {
        pid: std::process::id(),
        port,
        started_at: utc_now_iso(),
        db_path: db_path.to_string_lossy().to_string(),
    };
    std::fs::create_dir_all(&data_dir)?;
    std::fs::write(
        worker_state_path(&data_dir),
        serde_json::to_string_pretty(&state)?,
    )?;

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    // Spawn Ctrl+C handler
    let tx_ctrlc = shutdown_tx.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = tx_ctrlc.send(true);
        }
    });

    // Spawn authenticated local IPC listener
    let tx_ipc = shutdown_tx.clone();
    let ipc_sec_clone = ipc_secret.clone();
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let sec = ipc_sec_clone.clone();
                    let tx = tx_ipc.clone();
                    tokio::spawn(async move {
                        let _ = handle_ipc_client(stream, &sec, &tx).await;
                    });
                }
                Err(e) => {
                    tracing::warn!("IPC accept error: {e}");
                    break;
                }
            }
        }
    });

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .https_only(false) // Allows localhost wiremock in tests; production adapters use HTTPS URLs
        .build()?;
    let worker_id = format!("worker-{}", std::process::id());

    tracing::info!(
        "aryoclip-worker started (pid={}, port={}, db={})",
        state.pid,
        port,
        db_path.display()
    );

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        if let Err(e) = poll_and_process_once(&db_path, vault.as_ref(), &http, &worker_id).await {
            tracing::error!("worker tick error: {e}");
        }

        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(3)) => {}
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }

    let _ = std::fs::remove_file(worker_state_path(&data_dir));
    tracing::info!("aryoclip-worker shut down gracefully");
    Ok(())
}

async fn poll_and_process_once(
    db_path: &Path,
    vault: &dyn CredentialVault,
    http: &reqwest::Client,
    worker_id: &str,
) -> PublisherResult<()> {
    let mut conn = open_db(db_path)?;
    let concurrency = read_setting_u64(&conn, "worker_concurrency", 2).clamp(1, 8) as usize;
    let grace = read_setting_u64(&conn, "missed_schedule_grace_minutes", 60) as i64;
    let graph_ver = read_setting_str(&conn, "graph_api_version", DEFAULT_GRAPH_API_VERSION);
    let audit_str = read_setting_str(&conn, "tiktok_audit_status", "unaudited_private_only");
    let audit_state = match audit_str.as_str() {
        "ready" => CapabilityState::Ready,
        "disabled_pending_approval" => CapabilityState::DisabledPendingApproval,
        _ => CapabilityState::UnauditedPrivateOnly,
    };

    let claimed = claim_next_due_targets(&mut conn, worker_id, concurrency, 300, grace)?;
    for target in claimed {
        process_claimed_target(&conn, vault, http, &target, &graph_ver, audit_state).await?;
    }
    Ok(())
}

async fn handle_ipc_client(
    mut stream: TcpStream,
    expected_secret: &str,
    shutdown_tx: &watch::Sender<bool>,
) -> PublisherResult<()> {
    let (reader, mut writer) = stream.split();
    let mut line = String::new();
    let mut buf_reader = BufReader::new(reader);
    buf_reader.read_line(&mut line).await?;

    let req: IpcRequest = match serde_json::from_str(&line) {
        Ok(r) => r,
        Err(_) => {
            let resp = IpcResponse {
                ok: false,
                message: "invalid IPC payload".into(),
                pid: None,
            };
            writer
                .write_all(format!("{}\n", serde_json::to_string(&resp)?).as_bytes())
                .await?;
            return Ok(());
        }
    };

    // Constant-time IPC secret validation
    let valid = req.token.len() == expected_secret.len()
        && bool::from(req.token.as_bytes().ct_eq(expected_secret.as_bytes()));
    if !valid {
        let resp = IpcResponse {
            ok: false,
            message: "unauthorized IPC caller".into(),
            pid: None,
        };
        writer
            .write_all(format!("{}\n", serde_json::to_string(&resp)?).as_bytes())
            .await?;
        return Ok(());
    }

    let resp = match req.command.as_str() {
        "ping" => IpcResponse {
            ok: true,
            message: "pong".into(),
            pid: Some(std::process::id()),
        },
        "shutdown" => {
            let _ = shutdown_tx.send(true);
            IpcResponse {
                ok: true,
                message: "shutting_down".into(),
                pid: Some(std::process::id()),
            }
        }
        other => IpcResponse {
            ok: false,
            message: format!("unknown command: {other}"),
            pid: Some(std::process::id()),
        },
    };
    writer
        .write_all(format!("{}\n", serde_json::to_string(&resp)?).as_bytes())
        .await?;
    Ok(())
}

/// Sends an authenticated IPC command to the running worker, returning None if unreachable.
pub async fn send_ipc_command(data_dir: &Path, command: &str) -> PublisherResult<Option<WorkerStateFile>> {
    let state_file = worker_state_path(data_dir);
    if !state_file.is_file() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&state_file)?;
    let state: WorkerStateFile = match serde_json::from_str(&content) {
        Ok(s) => s,
        Err(_) => return Ok(None),
    };

    let vault = OsKeyringVault::new();
    let Some(secret) = vault.get_secret(IPC_SECRET_VAULT_KEY)? else {
        return Ok(None);
    };

    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", state.port)).await else {
        return Ok(None);
    };
    let req = IpcRequest {
        token: secret,
        command: command.to_string(),
    };
    stream
        .write_all(format!("{}\n", serde_json::to_string(&req)?).as_bytes())
        .await?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let resp: IpcResponse = serde_json::from_str(&line)
        .map_err(|e| PublisherError::Validation(format!("invalid IPC response: {e}")))?;
    if resp.ok {
        Ok(Some(state))
    } else {
        Ok(None)
    }
}

pub async fn get_service_status(data_dir: &Path) -> ServiceStatus {
    let bin = resolve_worker_binary();
    let active = send_ipc_command(data_dir, "ping").await.ok().flatten();
    let startup_enabled = is_os_startup_enabled();
    ServiceStatus {
        installed: bin.is_some(),
        running: active.is_some(),
        startup_enabled,
        pid: active.as_ref().map(|s| s.pid),
        port: active.as_ref().map(|s| s.port),
        started_at: active.map(|s| s.started_at),
        worker_binary_path: bin.map(|p| p.to_string_lossy().to_string()),
    }
}

pub async fn start_background_worker(data_dir: &Path) -> PublisherResult<ServiceStatus> {
    if let Some(_) = send_ipc_command(data_dir, "ping").await? {
        return Ok(get_service_status(data_dir).await);
    }
    let bin = resolve_worker_binary().ok_or_else(|| {
        PublisherError::NotFound(
            "aryoclip-worker binary not found next to executable; build aryoclip-worker first".into(),
        )
    })?;

    let mut cmd = Command::new(&bin);
    cmd.env("ARYOCLIP_DATA", data_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
    }
    cmd.spawn()?;

    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        if send_ipc_command(data_dir, "ping").await?.is_some() {
            break;
        }
    }
    Ok(get_service_status(data_dir).await)
}

pub async fn stop_background_worker(data_dir: &Path) -> PublisherResult<ServiceStatus> {
    let _ = send_ipc_command(data_dir, "shutdown").await?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    Ok(get_service_status(data_dir).await)
}

/// Configures OS login startup (explicit user opt-in only).
pub fn set_os_startup_enabled(enabled: bool) -> PublisherResult<()> {
    #[cfg(windows)]
    {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let val_name = "AryoClipPublisherWorker";
        if enabled {
            let bin = resolve_worker_binary().ok_or_else(|| {
                PublisherError::NotFound("aryoclip-worker.exe not found".into())
            })?;
            let status = Command::new("reg")
                .args([
                    "add",
                    key,
                    "/v",
                    val_name,
                    "/t",
                    "REG_SZ",
                    "/d",
                    &format!("\"{}\"", bin.display()),
                    "/f",
                ])
                .status()?;
            if !status.success() {
                return Err(PublisherError::Validation(
                    "failed to register Windows startup entry".into(),
                ));
            }
        } else {
            let _ = Command::new("reg")
                .args(["delete", key, "/v", val_name, "/f"])
                .status();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err(PublisherError::Unsupported(
            "OS startup registration is currently implemented for Windows; macOS LaunchAgent and Linux systemd user service templates are provided in docs.".into(),
        ))
    }
}

pub fn is_os_startup_enabled() -> bool {
    #[cfg(windows)]
    {
        let out = Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "AryoClipPublisherWorker",
            ])
            .output();
        matches!(out, Ok(o) if o.status.success())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn read_setting_u64(conn: &rusqlite::Connection, key: &str, default: u64) -> u64 {
    conn.query_row(
        "SELECT value_json FROM publisher_settings WHERE key = ?1",
        [key],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str::<u64>(&s).ok())
    .unwrap_or(default)
}

fn read_setting_str(conn: &rusqlite::Connection, key: &str, default: &str) -> String {
    conn.query_row(
        "SELECT value_json FROM publisher_settings WHERE key = ?1",
        [key],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str::<String>(&s).ok())
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| default.to_string())
}
