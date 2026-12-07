//! Standalone background scheduler & upload worker for AryoClip Social Publisher.
//! Runs independently of the Tauri UI window lifecycle.

use std::path::PathBuf;

fn resolve_data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("ARYOCLIP_DATA").or_else(|| std::env::var_os("KLIPKU_DATA")) {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local").join("share"))
        .unwrap_or_else(|| PathBuf::from("."));

    let primary = base.join("AryoClip");
    let legacy = base.join("Klipku");
    if !primary.exists() && legacy.exists() {
        legacy
    } else {
        primary
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let data_dir = resolve_data_dir();
    if let Err(err) = aryoclip_lib::publisher::background_scheduler::run_worker_daemon(data_dir).await {
        tracing::error!("aryoclip-worker exited with error: {}", err);
        std::process::exit(1);
    }
}
