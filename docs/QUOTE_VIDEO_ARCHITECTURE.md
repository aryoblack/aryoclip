# AI Quote Video Generator — Architecture & Repository Audit

## 1. Hasil Audit Repository Existing

### Entry Points & Runtime
- **Desktop Shell:** Tauri v2 (Rust + WebView2) pada `src-tauri/src/main.rs` (`tauri.conf.json`, `capabilities/default.json`), yang menjalankan backend Python lokal pada `127.0.0.1:<port>` dengan token acak `ARYOCLIP_TOKEN`. *(Catatan: proyek sebelumnya bermigrasi dari Electron ke Tauri v2; seluruh bridge UI tetap kompatibel melalui `ui/js/tauri-bridge.js`.)*
- **Web Local (Docker):** `backend/web.py` (`WEB=1`) menyajikan `ui/` dan proxy `/api/*` + `/web-info` ke FastAPI.
- **Backend Entrypoint:** `backend/server.py` (FastAPI `app`, CORS, token middleware, payload size limit, router mounting, `startup` hook).
- **Frontend:** `ui/index.html`, `ui/style.css`, dan Native ES Modules di `ui/js/` (`core.js`, `nav.js`, `main.js`, serta modul per-view).

### Komponen Existing yang Digunakan Kembali (Reuse)
| Komponen | File | Peran di AI Quote Video Generator |
| :--- | :--- | :--- |
| Konfigurasi & Path | `backend/config.py` | `DATA`, `FFMPEG`, `FFPROBE`, `FONTS`, `PROVIDERS`, `NO_WINDOW` |
| Database SQLite | `backend/db.py` | Thread-safe `db.conn()`, `new_id()`, `now()`, migrasi non-destruktif |
| Manajemen API Key | `backend/keys.py` | Penyimpanan aman API key via keyring / env (`WEB=1`) |
| Abstraksi LLM | `backend/ai_providers.py` | `AIProviderInterface`, `get_provider()` (Groq, Gemini, OpenAI, OpenRouter, Custom/Local) |
| TTS & Audio Timing | `backend/narrator.py` | `synthesize_tts()` (`edge-tts` + Windows SAPI fallback), `build_timed_words()`, `probe_duration()` |
| Subtitle ASS / SRT / VTT | `backend/captions.py` | `build_ass()`, `build_srt()`, `build_vtt()`, `ass_color()`, gaya Karaoke/Pop/Bounce |
| Preset Gaya Caption | `backend/styles.py` | `caption_styles` & font bundel OFL (`Anton`, `Bebas Neue`, `Archivo Black`, `Poppins`) |
| Hardware Acceleration | `backend/hwaccel.py` | Deteksi encoder GPU (`nvenc`/`qsv`/`amf`) + fallback `libx264` |
| Logging & Redaksi | `backend/logging_util.py` | `get_logger()`, `redact_secrets()` |

---

## 2. Arsitektur Modul Baru (`backend/quote_video/`)

```mermaid
flowchart TB
    UI["ui/js/quote_video.js + ui/index.html"] -->|"/api/quote-video/v1/*"| API["backend/routers/quote_video.py"]
    API --> SVC["Services: Niche, Project, Quote/Script/Storyboard, Asset, Voice, Subtitle, Template"]
    SVC --> PROV["Providers: LLMProvider, TTSProvider, VisualProvider, RenderProvider"]
    SVC --> DB["SQLite (db.py + quote_video_schema.sql)"]
    API --> Q["Background Render Worker (SQLite render_jobs)"]
    Q --> REN["FFmpeg Render Engine (subprocess arg-list aman + hwaccel)"]
```

### Pemisahan Tanggung Jawab
- `backend/quote_video/providers.py`: `LLMProvider`, `TTSProvider`, `VisualProvider`, `RenderProvider` (abstraksi berbasis existing `ai_providers.py`, `narrator.py`, lokal filesystem/stock, dan FFmpeg).
- `backend/quote_video/niches.py`: CRUD & seed 11 default niche (Motivasi, Bisnis, Finansial, Percintaan, Islami, Self Improvement, Gaming, Kehidupan, Edukasi, Fakta Unik, Custom).
- `backend/quote_video/generator.py`: AI Quote, Script, dan Storyboard Generator dengan validasi JSON terstruktur & retry terbatas + fallback lokal non-cloud.
- `backend/quote_video/assets.py`: Visual Asset Manager (upload JPG/PNG/WebP/MP4, validasi file/ekstensi/ukuran, metadata lisensi & attribution).
- `backend/quote_video/templates.py`: 7 Video Template bawaan (Cinematic, Minimalist, Dark Aesthetic, Nature, Luxury, Motivational, Emotional) terpisah dari renderer.
- `backend/quote_video/renderer.py`: FFmpeg Render Engine (1080x1920, 720x1280, 1080x1080, 1920x1080; Ken Burns zoom/pan gambar, dark overlay, blur, audio ducking, ASS subtitle) + persistent SQLite background queue (`render_jobs`).
- `backend/routers/quote_video.py`: FastAPI router dengan prefix `/api/quote-video/v1`.

---

## 3. File Baru, File Dimodifikasi & Risiko Kompatibilitas

### File Baru
- `backend/quote_video/__init__.py`, `providers.py`, `niches.py`, `generator.py`, `assets.py`, `templates.py`, `renderer.py`, `quote_schema.sql`
- `backend/routers/quote_video.py`
- `ui/js/quote_video.js`
- `scripts/test_quote_video.py`

### File Dimodifikasi
- `backend/db.py`: panggil `quote_video` schema init (non-destruktif, `CREATE TABLE IF NOT EXISTS`).
- `backend/server.py`: mount `quote_video.router`.
- `ui/index.html`, `ui/style.css`, `ui/js/nav.js`, `ui/js/main.js`: tambah menu & tampilan **AI Quote Video** tanpa mengubah layout atau modul clipping existing.
- `scripts/fetch-engine.ps1`, `scripts/fetch-engine.sh`, `scripts/build-patch.py`: ikut menyalin folder `backend/quote_video/`.

### Mitigasi Risiko & Backward Compatibility
- **Tidak ada perubahan destruktif pada tabel existing** (`sessions`, `clips`, `caption_styles`, `settings`).
- **Prefix API terpisah** (`/api/quote-video/v1`) sehingga tidak bentrok dengan endpoint clipping existing.
- **Resource lock render:** Worker antrian Quote Video berjalan sekuensial/terkontrol agar tidak bentrok CPU/RAM dengan pipeline clipping.
