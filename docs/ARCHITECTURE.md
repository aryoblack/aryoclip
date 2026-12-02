# Architecture Overview — AryoClip (Current Klipku Baseline & Target Architecture)

Dokumen ini memetakan arsitektur existing secara menyeluruh serta struktur target modular untuk **AryoClip** tanpa merusak kompatibilitas fitur yang sudah berjalan.

---

## 1. High-Level System Architecture

Aplikasi mendukung dua mode runtime dari basis kode yang sama:
1. **Desktop Mode (Windows & macOS):** Proses utama **Electron** menjalankan interpreter Python bundel (`engine/python`) di background pada loopback `127.0.0.1:<random_port>` dengan autentikasi token per-sesi, lalu memuat UI lokal (`ui/index.html`) di `BrowserWindow`.
2. **Local Web / Container Mode (Docker):** Entrypoint `backend/web.py` membungkus aplikasi FastAPI `server.app` di bawah prefix `/api`, menyajikan file statis `ui/` pada origin yang sama, dan menyediakan endpoint streaming upload (`/api/web-upload/{kind}`).

```mermaid
flowchart TB
    subgraph Client["UI Layer (Vanilla HTML/CSS + ES Modules)"]
        UI_Main["ui/js/main.js & nav.js"]
        UI_Create["ui/js/create.js\n(Input & Batch Queue)"]
        UI_Session["ui/js/session.js\n(SSE Progress & Clip Gallery)"]
        UI_Editor["ui/js/editor.js & exports.js\n(Timeline, Crop, Captions, Variants)"]
        UI_Settings["ui/js/settings.js\n(AI Providers, Hardware, BGM, Updates)"]
    end

    subgraph Shell["Desktop Shell (Electron — Optional in Web Mode)"]
        MainJS["electron/main.js\n• Spawn Python Backend\n• Hot-Patch Loader & Rollback\n• Native File/Folder Dialogs"]
        PreloadJS["electron/preload.js\n• contextBridge (window.klipku)"]
    end

    subgraph Backend["Python Backend (FastAPI — 127.0.0.1)"]
        ServerPy["backend/server.py & web.py\n(Auth Middleware + REST + SSE)"]
        VariantsPy["backend/variants.py\n(Multi-Format Export Router)"]
        PipelinePy["backend/pipeline.py\n(Single Worker Queue & Event Bus)"]
        DBPy["backend/db.py\n(SQLite WAL + Safe Migrations)"]
        KeysPy["backend/keys.py\n(OS Keyring / Env Credentials)"]
    end

    subgraph Engine["Media & AI Processing Layer"]
        FetchPy["fetch.py\n(yt-dlp + Deno + Cookies + Heatmap)"]
        TransPy["transcribe.py & whisper_local.py\n(Groq Whisper API / Faster-Whisper)"]
        DetectPy["detect.py & translate.py\n(LLM Highlight & Subtitle Translation)"]
        TrackPy["tracking.py\n(FFmpeg Pipe + OpenCV YuNet ONNX)"]
        RenderPy["render.py, captions.py & hwaccel.py\n(Single-Pass FFmpeg + libass + BGM)"]
    end

    UI_Main <-->|"IPC (contextBridge)"| PreloadJS
    PreloadJS <--> MainJS
    MainJS -->|"spawn + env token"| ServerPy
    Client <-->|"REST + SSE (X-Klipku-Token)"| ServerPy
    ServerPy --> VariantsPy
    ServerPy --> PipelinePy
    ServerPy --> DBPy
    ServerPy --> KeysPy
    PipelinePy --> FetchPy
    PipelinePy --> TransPy
    PipelinePy --> DetectPy
    PipelinePy --> TrackPy
    PipelinePy --> RenderPy
```

---

## 2. Directory & Module Mapping

| Path | Layer | Tanggung Jawab Saat Ini |
| :--- | :--- | :--- |
| `electron/main.js` | Infrastructure / Shell | Single-instance lock, mencari port kosong, men-spawn Python backend, manajemen hot-patch & auto-rollback (<5 dtk crash), handler IPC dialog & shell. |
| `electron/preload.js` | Infrastructure / IPC | Mengekspos fungsi aman terbatas ke `window.klipku` dengan `contextIsolation: true`. |
| `ui/index.html`, `ui/style.css` | UI Layer | Markup SPA multi-view (`view-create`, `view-session`, `view-editor`, `view-history`, `view-settings`) dan styling CSS. |
| `ui/js/*.js` | UI Layer | 8 modul ES (`core.js`, `nav.js`, `create.js`, `session.js`, `editor.js`, `exports.js`, `settings.js`, `main.js`). |
| `backend/server.py` | API Layer | FastAPI app utama, middleware validasi token, endpoint sistem, settings, sessions, clips, preview, subtitle, caption styles, dan media streaming. |
| `backend/web.py` | API Layer (Web/Docker) | Wrapper same-origin untuk container Docker, `TrustedHostMiddleware` (`127.0.0.1`, `localhost`), `Referrer-Policy: no-referrer`, upload streaming (maks 4 GB video). |
| `backend/variants.py` | API + Application Layer | Endpoint `/clips/{cid}/exports` dan `/exports/{vid}/*` dengan snapshot revisi *immutable*. |
| `backend/pipeline.py` | Application Layer | Antrean `queue.Queue` dengan 1 daemon thread (`klipku-worker`), event ring buffer (`_events`) untuk SSE, orkestrasi `fetch → transcribe → detect → render`. |
| `backend/fetch.py` | Video / Ingestion Layer | Ekstraksi video & heatmap *Most Replayed* via `yt-dlp`, validasi Netscape `cookies.txt`, ekstraksi cookies browser. |
| `backend/transcribe.py` | AI Service Layer | Ekstraksi chunk MP3 20 menit (16 kHz mono 32 kbps) dan transkripsi kata via Groq Whisper API dengan retry rate-limit (HTTP 429). |
| `backend/whisper_local.py` | AI Service Layer | Unduh model HuggingFace (`small`, `turbo`) ke `%APPDATA%` dan inferensi lokal dengan `faster-whisper` (`cpu` int8 / `cuda` float16). |
| `backend/detect.py` | AI Service Layer | Segmentasi kalimat, injeksi penanda `[MOST REPLAYED]`, pemilihan momen & kompilasi via LLM, skor Hook/Flow/Value, generasi judul AIDA & caption sosmed. |
| `backend/translate.py` | AI Service Layer | Pengelompokan frasa dan penerjemahan subtitle yang dipetakan kembali ke indeks kata (`caption_overrides`). |
| `backend/tracking.py` | AI / Vision Layer | Decode frame 640px @ 8fps via FFmpeg pipe, deteksi wajah YuNet ONNX, deteksi pergantian shot HSV/pixel diff, deteksi kotak facecam statis, smooth panning & skor pembicara aktif. |
| `backend/captions.py` | Video Processing Layer | Generator subtitle `.ass` (highlight per kata, animasi `pop`/`bounce`, overlay judul 3 detik, watermark teks) dan `.srt`. |
| `backend/render.py` | Video Processing Layer | Penyusunan `filter_complex` FFmpeg untuk 5 format rasio, multi-segmen concat dengan crossfade mikro (`afade`), normalisasi audio (`loudnorm`), auto-ducking BGM (`sidechaincompress`), dan preview 1-frame. |
| `backend/hwaccel.py` | Video Processing Layer | Deteksi & pemilihan encoder H.264 hardware (`nvenc`, `qsv`, `amf`, `videotoolbox`) dengan fallback otomatis ke `libx264`. |
| `backend/db.py` & `*.sql` | Database Layer | Koneksi SQLite per-thread, skema `sessions`, `transcripts`, `clips`, `caption_styles`, `crop_tracks`, `settings`, `export_revisions`, `export_jobs`, serta migrasi otomatis. |
| `backend/keys.py` | Security / Infra Layer | Penyimpanan API key di OS Keyring (Desktop) atau memori/env (Web). |
| `backend/app_update.py` & `ytdlp_update.py` | Infrastructure Layer | Pembaruan aplikasi dari GitHub Releases (hot-patch ZIP / full installer dengan verifikasi SHA256) dan pembaruan wheel `yt-dlp` dari PyPI. |

---

## 3. Database Schema Overview

```mermaid
erDiagram
    sessions ||--o| transcripts : "1:1"
    sessions ||--o{ clips : "1:N"
    caption_styles ||--o{ clips : "styles"
    clips ||--o| crop_tracks : "1:1 cache"
    clips ||--o{ export_revisions : "1:N snapshots"
    export_revisions ||--o{ export_jobs : "1:N variants"

    sessions {
        TEXT id PK
        TEXT source_type "url | file"
        TEXT stage "queued..done|error|cancelled"
        TEXT provider
        TEXT model
        TEXT opts "JSON session options"
        TEXT heatmap "JSON YouTube Most Replayed"
    }
    transcripts {
        TEXT session_id PK,FK
        TEXT engine
        TEXT words "JSON word timestamps"
        TEXT segments "JSON segments"
    }
    clips {
        TEXT id PK
        TEXT session_id FK
        INTEGER rank
        REAL start_s
        REAL end_s
        INTEGER score_total
        TEXT hook_title
        TEXT social_caption
        TEXT format "face916|gaming916|blurbg916|square|landscape"
        TEXT segments "JSON compilation segments"
        TEXT caption_overrides "JSON word edits/translations"
        TEXT format_options "JSON per-format framing"
        TEXT status "pending..done|failed|cancelled"
    }
    crop_tracks {
        TEXT clip_id PK,FK
        TEXT mode
        TEXT path "JSON shots + tracks + facecam"
    }
    export_revisions {
        TEXT id PK
        TEXT clip_id FK
        TEXT snapshot "Immutable JSON clip+session+words+style"
        TEXT analysis "Cached tracking JSON"
    }
    export_jobs {
        TEXT id PK
        TEXT revision FK
        TEXT format
        TEXT resolution
        TEXT status
        TEXT output
    }
```

---

## 4. Target Clean Layering for AryoClip (Phase 3–6)

Untuk memenuhi prinsip *Separation of Concerns* tanpa *overengineering* (tetap monolit lokal yang cepat, bukan microservices):

1. **API Layer (`backend/routers/`):** Memecah `backend/server.py` ke router terpisah berdasarkan domain (`system.py`, `settings.py`, `sessions.py`, `clips.py`, `styles.py`, `exports.py` / `variants.py`) dengan dokumentasi OpenAPI yang rapi.
2. **AI Service Layer (`backend/ai/`):** Menyediakan `AIProviderInterface` (`groq`, `gemini`, `openai`, `openrouter`, `local`) yang menstandarkan konfigurasi, daftar model, *connection test*, timeout, dan *structured JSON parsing*.
3. **Video Processing Layer (`backend/media/`):** Menjaga `proc.py`, `render.py`, `tracking.py`, `captions.py`, dan `hwaccel.py` tetap murni bebas dari state HTTP/FastAPI, serta menerima konfigurasi eksplisit (mudah diuji secara unit).
4. **Database Layer (`backend/db.py`):** Menambahkan manajemen penutupan koneksi (`close_conn()`), transaksi eksplisit, serta perluasan tabel/kolom non-destruktif untuk manajemen proyek AryoClip.
5. **UI Layer (`ui/js/`):** Memperluas arsitektur ES Module yang sudah terbentuk dengan komponen Dashboard, Project Workspace, Queue View, dan tema identitas **AryoClip (Deep Teal `#115E59`)**.
