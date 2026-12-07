# AryoClip Social Media Auto Publisher

## Architecture Overview
The Social Publisher module is built as a modular Rust subsystem (`src-tauri/src/publisher/`) inside `aryoclip_lib`, shared by:
1. **AryoClip Desktop (`aryoclip`)** — Tauri v2 application exposing `pub_*` IPC commands to `ui/js/social_publisher.js`.
2. **AryoClip Background Worker (`aryoclip-worker`)** — Standalone Rust daemon binary (`src-tauri/src/bin/aryoclip_worker.rs`) that runs outside the Tauri window lifecycle, executes scheduled/queued uploads, recovers crashed leases, and communicates with the desktop UI over an authenticated local IPC channel.

The existing Python clipping engine (`backend/`) and its SQLite tables remain untouched. Both processes access `%APPDATA%\AryoClip\aryoclip.db` (or legacy `klipku.db`) in SQLite `WAL` mode with `PRAGMA foreign_keys = ON` and `busy_timeout = 30000`.

## SQLite Additive Schema
Managed by `publisher_schema_migrations` (`src-tauri/src/publisher/migrations.rs`):
- `social_accounts`: Connected Facebook Pages, TikTok Creator accounts, and capability state (`ready`, `unaudited_private_only`, `disabled_pending_approval`, `not_supported`).
- `social_tokens_metadata`: Token expiry, scopes, health, and OS Credential Vault key references (`vault_access_ref`, `vault_refresh_ref`). **Plaintext tokens and client secrets are never stored in SQLite.**
- `publish_jobs`: Post metadata, local video path, UTC `scheduled_at`, user `timezone`, `catch_up_policy`, and `overall_status` (including `PARTIAL_SUCCESS`).
- `publish_targets`: Per-target state machine (`DRAFT`, `SCHEDULED`, `QUEUED`, `PROCESSING`, `UPLOADING`, `PUBLISHING`, `PUBLISHED`, `RETRY_WAIT`, `FAILED`, `PAUSED`, `CANCELLED`, `AUTH_REQUIRED`, `NEEDS_USER_ACTION`), `idempotency_key`, worker lease (`lease_owner`, `lease_expires_at`), and provider IDs/URLs.
- `publish_logs`: Secret-redacted audit logs per job/target.
- `publisher_settings`: Configurable `graph_api_version`, `worker_concurrency`, `tiktok_audit_status`, `oauth_broker_url`, `startup_opt_in`, etc.

## OAuth Setup & Scopes
### Confidential Client Security
Client secrets are **never** embedded in frontend JavaScript. Two supported arrangements:
1. **OAuth Broker URL (Recommended for distribution)**: Set `oauth_broker_url` in Publisher Settings to your backend OAuth exchange endpoint so `client_secret` stays on your server.
2. **BYO Developer App Credentials (Self-hosted / Testing)**: Enter your App ID/Key and App Secret in Publisher Settings. Secrets are written directly to the OS Credential Manager (`AryoClipPublisher`) and never returned to the UI.

### Facebook (Meta Graph API)
- **Scopes**: `pages_show_list`, `pages_read_engagement`, `pages_manage_posts`.
- **Supported Targets**: Facebook Page Feed Video (`facebook_page_feed`) and Facebook Page Reels (`facebook_page_reel`).
- **Personal Profile**: Explicitly marked `NOT_SUPPORTED` because Meta Graph API removed `publish_actions` and provides no authorized personal profile publishing endpoint.
- **Graph API Version**: Centrally configurable in Publisher Settings (`graph_api_version`, default `v22.0`).

### TikTok Content Posting API (Direct Post v2)
- **Scopes**: `user.info.basic`, `video.publish`.
- **Workflow**:
  1. Queries `/v2/post/publish/creator_info/query/` before publishing.
  2. Displays creator nickname, dynamic `privacy_level_options`, interaction toggles, and enforces `max_video_post_duration_sec`.
  3. Requires explicit user consent (`user_consent_confirmed`) and supports `is_aigc` labeling.
  4. Initializes Direct Post (`/v2/post/publish/video/init/`, `FILE_UPLOAD`), uploads chunks with `Content-Range`, and polls `/v2/post/publish/status/fetch/`.
- **Audit State**: Unaudited apps are restricted to `SELF_ONLY` (private) posts (`unaudited_private_only`). Set `tiktok_audit_status` to `ready` only after TikTok approves your app for public posting.

## Background Service Installation & Startup
- **Windows**: Managed from **Social Publisher -> Overview / Settings**. Enabling *"Jalankan worker saat login OS"* writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\AryoClipPublisherWorker` (opt-in only).
- **macOS (`LaunchAgent` template)**: Place `~/Library/LaunchAgents/com.aryocoding.aryoclip.worker.plist` pointing to `aryoclip-worker` with `RunAtLoad = true`.
- **Linux (`systemd --user` template)**: Place `~/.config/systemd/user/aryoclip-worker.service` (`ExecStart=/path/to/aryoclip-worker`, `Restart=on-failure`) and run `systemctl --user enable --now aryoclip-worker`.

## Testing
Run all Rust publisher tests (with `wiremock` and temporary SQLite databases — no real social accounts required):
```powershell
cd src-tauri
cargo test
```
