# Architecture Audit — AryoClip

Tanggal Audit: 2026-12-03  
Versi Aplikasi: `1.6.0` (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`)

---

## 1. Temuan Arsitektur Aktual (Penting)

Berdasarkan pemeriksaan langsung terhadap repository:

- **Desktop Shell:** **Tauri v2** (`tauri = "2"`, `tauri-plugin-dialog = "2"`, `tauri-build = "2"`, `@tauri-apps/cli = ^2.9.6`).
- **Peran Rust (`src-tauri/src/main.rs`):** Rust berperan sebagai **desktop shell & sidecar process manager**, bukan engine pemrosesan video/SQLite utama. Rust melakukan:
  - Spawn backend Python (`engine/python/python.exe engine/backend/server.py --port <free_port>`) dengan token acak per sesi (`ARYOCLIP_TOKEN` / `KLIPKU_TOKEN`).
  - Menyediakan command Tauri untuk info backend, log, dialog file/folder native, pembukaan folder/URL eksternal, relaunch, dan instalasi update.
  - Menghentikan child process Python saat `RunEvent::Exit` / `Drop`.
- **Core Backend Engine (`backend/`):** **Python 3.11 + FastAPI (`0.115.6`) + Uvicorn (`0.34.0`)**, menjalankan:
  - SQLite (`backend/db.py`, `backend/schema.sql`, `backend/export_schema.sql`, `backend/quote_video/quote_schema.sql`)
  - FFmpeg / FFprobe (`engine/bin/ffmpeg.exe`, `ffprobe.exe`)
  - OpenCV (`opencv-python-headless 4.10.0.84` + YuNet face detection ONNX)
  - Transkripsi lokal (`faster-whisper 1.2.1`) & online (Groq Whisper)
  - AI Provider abstraction (`backend/ai_providers.py`)
  - Background worker thread (`backend/pipeline.py`, `backend/quote_video/renderer.py`)
- **Frontend (`ui/`):** HTML5, CSS (`ui/style.css`), dan Native ES Modules (`ui/js/*.js`) tanpa bundler framework. Dapat berjalan di WebView2 Tauri maupun mode Web/Docker (`ARYOCLIP_WEB=1`).

> **Catatan Arsitektur untuk Upgrade:** Karena seluruh database SQLite, FFmpeg pipeline, Faster-Whisper, dan AI Provider saat ini berada di `backend/` (Python FastAPI) dan dijalankan sebagai sidecar oleh Rust Tauri v2, modul baru (**Campaign, AI Analyzer, Clip Selector, Quality Control, Publishing, Analytics, Earnings**) harus dibangun selaras dengan arsitektur hybrid Tauri + Python sidecar ini (atau secara bertahap menambahkan command Tauri jika diperlukan), tanpa rewrite destruktif.

---

## 2. Struktur Folder Repository

```text
klipku/
├── src-tauri/                  # Tauri v2 desktop shell (Rust)
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/main.rs             # Sidecar launcher & 11 Tauri commands
├── backend/                    # Core Python FastAPI engine
│   ├── server.py               # Entrypoint FastAPI + CORS + token middleware + startup
│   ├── config.py               # Path, env vars, PROVIDERS config
│   ├── db.py                   # SQLite connection pool (per-thread), WAL, migrasi
│   ├── schema.sql              # Schema utama (sessions, transcripts, caption_styles, clips, crop_tracks, settings, youtube_uploads)
│   ├── export_schema.sql       # Schema multi-variant export (export_revisions, export_jobs)
│   ├── ai_providers.py         # AIProviderInterface + OpenAICompatProvider
│   ├── pipeline.py             # Worker queue fetch -> transcribe -> detect -> render + SSE events
│   ├── detect.py               # Deteksi momen viral LLM + heatmap scoring
│   ├── transcribe.py           # Transkripsi (Faster-Whisper / Groq)
│   ├── tracking.py             # Face tracking (YuNet ONNX) & shot detection
│   ├── render.py               # FFmpeg rendering (face916, blurbg916, square, landscape, gaming916)
│   ├── captions.py / styles.py # Subtitle ASS & preset caption
│   ├── thumbnail.py            # Generator thumbnail FFmpeg (16:9 & 9:16)
│   ├── narrator.py             # Auto-Narasi video hening + TTS (edge-tts / SAPI)
│   ├── keys.py                 # Keyring (Windows Credential Manager / macOS Keychain) + web env
│   ├── routers/                # FastAPI routers (13 router files)
│   └── quote_video/            # Modul AI Quote Video Generator (modular package + 9 tabel DB)
├── ui/                         # Frontend HTML/CSS/ES Modules
│   ├── index.html
│   ├── style.css
│   └── js/                     # core.js, nav.js, main.js, dashboard.js, create.js, session.js, editor.js, etc.
├── engine/                     # Bundled runtime (python/, bin/ffmpeg, models/, fonts/, backend/)
├── scripts/                    # Build, fetch-engine, unit/integration/regression tests
└── docs/                       # Dokumentasi teknis
```

---

## 3. Tauri Commands & Events Existing (`src-tauri/src/main.rs`)

Tauri `invoke_handler` mendaftarkan **11 command**:
1. `backend_info` — mengembalikan `{ url, token }` backend lokal
2. `backend_log` — mengembalikan 250 baris log terakhir sidecar Python
3. `open_path(path)` — membuka folder di `explorer.exe`
4. `show_item(path)` — menyorot file di Explorer (dengan blokir ekstensi berbahaya `BLOCKED_EXTS`)
5. `open_external(url)` — membuka URL `http://` atau `https://`
6. `pick_video` — native file dialog video
7. `pick_folder` — native folder dialog
8. `pick_image` — native file dialog gambar
9. `pick_audio` — native file dialog audio
10. `app_relaunch` — `app.restart()`
11. `install_update(path)` — menjalankan installer `.exe` terverifikasi di `updates/`

Event real-time ke UI tidak memakai Tauri event emitter, melainkan **SSE (Server-Sent Events)** dari FastAPI (`pipeline.emit` / `events_since`) dan polling HTTP (`/active`, `/render-jobs/{id}`).

---

## 4. FastAPI Routers Existing (`backend/server.py`)

1. `system_router` (`routers/system.py`) — health, version, update
2. `settings_router` (`routers/settings.py`) — settings, API keys (`keys.py`), whisper, watermark, BGM, cookies
3. `sessions_router` (`routers/sessions.py`) — CRUD sesi & pipeline run
4. `clips_router` (`routers/clips.py`) — detail klip, layout, words, render ulang, preview, download
5. `styles_router` (`routers/styles.py`) — preset subtitle & font
6. `dashboard_router` (`routers/dashboard.py`) — statistik ringkas dashboard
7. `discovery_router` (`routers/discovery.py`) — Viral Radar / pencarian topik
8. `youtube_router` (`routers/youtube.py`) — OAuth YouTube, generate thumbnail, upload ke YouTube
9. `watchlist_router` (`routers/watchlist.py`) — daftar pantau channel/sumber
10. `narrate_router` (`routers/narrate.py`) — Narasi Hening
11. `audio_router` (`routers/audio.py`) — Extract Audio (MP4 & YouTube)
12. `quote_video_router` (`routers/quote_video.py`) — AI Quote Video Generator (`/api/quote-video/v1/*`)
13. `export_router` (`variants.py`) — Multi-variant exports

---

## 5. Risiko Backward Compatibility

1. **Database Lama (`aryoclip.db` / `klipku.db`):** Banyak pengguna sudah memiliki data di `sessions`, `clips`, `caption_styles`, `youtube_uploads`, `quote_projects`. Migrasi wajib non-destruktif (`CREATE TABLE IF NOT EXISTS`, `ALTER TABLE ADD COLUMN` idempoten seperti `_migrate()` di `db.py`).
2. **Dual Env & Header Compatibility:** Kode existing mendukung `ARYOCLIP_*` dan legacy `KLIPKU_*` (`X-AryoClip-Token` / `X-Klipku-Token`). Jangan hapus kompatibilitas ini.
3. **Engine Sync (`engine/backend/`):** Perubahan pada `backend/` harus selalu disinkronkan ke `engine/backend/` agar Tauri desktop app menggunakan kode terbaru.
4. **Keamanan Credential:** API key disimpan via `keyring` (`keys.py`) di Desktop dan env/memori di Web, tidak pernah di SQLite. Tabel baru tidak boleh menyimpan token OAuth/API key dalam plaintext tanpa enkripsi/keyring.
