# Existing Features Inventory — AryoClip

Dokumen ini mencatat seluruh fitur yang sudah berjalan di AryoClip berdasarkan audit kode aktual agar tidak terjadi duplikasi atau regresi saat upgrade ke **AI Auto Clipper**.

---

## 1. Fitur UI & Navigasi (`ui/index.html`, `ui/js/nav.js`)

| Menu Sidebar | View ID | Modul JS | Router Backend | Status |
|---|---|---|---|---|
| Dashboard | `view-dashboard` | `dashboard.js` | `routers/dashboard.py` | Aktif |
| Buat Klip | `view-create` | `create.js` | `routers/sessions.py` | Aktif |
| Viral Radar | `view-discovery` | `discovery.js` | `routers/discovery.py`, `routers/watchlist.py` | Aktif |
| Narasi Hening | `view-narrate` | `narrate.js` | `routers/narrate.py` | Aktif |
| AI Quote Video | `view-quote` | `quote_video.js` | `routers/quote_video.py` | Aktif |
| Extract Audio | `view-audio` | `audio.js` | `routers/audio.py` | Aktif |
| Antrian | `view-queue` | `queue.js` | `routers/sessions.py`, `pipeline.py` | Aktif |
| History | `view-history` | `exports.js` / `session.js` | `routers/sessions.py`, `routers/clips.py` | Aktif |
| Pengaturan | `view-settings` | `settings.js`, `youtube.js` | `routers/settings.py`, `routers/youtube.py` | Aktif |

---

## 2. Kapabilitas AI Existing

- **AI Provider Abstraction (`backend/ai_providers.py`):**
  - Mendukung `groq`, `gemini`, `openrouter`, `openai`, dan `custom` (Ollama/LM Studio).
  - Fitur: `chat()`, `list_models()`, `test_connection()`, timeout & redact secrets.
  - *Celah untuk Upgrade:* Belum ada tracking penggunaan token, estimasi biaya (`ai_usage_logs`), rate limiter per provider, atau abstraction terpisah untuk Whisper API / local fallback terpadu.
- **Transkripsi (`backend/transcribe.py`, `backend/whisper_local.py`):**
  - Mendukung `faster-whisper` lokal dan `groq:whisper-large-v3-turbo` online dengan word-level timestamps (`words` + `segments`).
  - *Celah untuk Upgrade:* Belum ada dukungan langsung ke OpenAI Whisper API (`whisper-1`) via abstraction yang seragam.
- **Clip Detection (`backend/detect.py`):**
  - Membaca transkrip bernomor per jendela kata, menandai `[MOST REPLAYED XX%]` dari heatmap YouTube, memberi skor (`hook`, `flow`, `value`, `score_total`), alasan, `hook_title`, `social_caption`, dan `peak`.
  - *Celah untuk Upgrade:* Belum ada topic extraction terstruktur, storytelling arc detection, context validation terpisah, duplicate clip detection antar-campaign, serta campaign-aware rules.
- **AI Quote Video (`backend/quote_video/`):**
  - Sudah memiliki modul terpisah (`niches.py`, `templates.py`, `assets.py`, `generator.py`, `voice_clone.py`, `renderer.py`) dengan 9 tabel DB dan worker queue sendiri.

---

## 3. Pipeline Video & FFmpeg Existing

- **Rendering (`backend/render.py`):**
  - Mendukung format `face916`, `blurbg916`, `square`, `landscape`, `gaming916`.
  - Resolusi: `720p`, `1080p`, `2k`, `4k` (`variants.py`).
  - Face tracking & shot detection (`tracking.py` dengan YuNet ONNX).
  - Hardware acceleration (`hwaccel.py`: NVENC, QSV, AMF, VideoToolbox fallback libx264).
  - Subtitle ASS (`captions.py`, `styles.py`) dengan animasi `none`, `pop`, `bounce`, `karaoke` dan word highlighting.
  - Watermark, BGM ducking (`sidechaincompress`), normalisasi audio (`loudnorm`), dan hook teaser 5 detik (`hook_clip_on`).
- **Thumbnail (`backend/thumbnail.py`):**
  - Auto thumbnail 16:9 dan 9:16 dengan color pop sinematik, vignette, bingkai aksen, gradient scrim, dan tipografi hook two-tone.

---

## 4. Publishing & Queue Existing

- **YouTube Integration (`backend/routers/youtube.py`):**
  - Sudah mendukung OAuth YouTube, upload video dari klip, dan auto-attach thumbnail (`youtube_uploads` table).
  - *Celah untuk Upgrade:* Belum ada TikTok & Instagram official API integration, belum ada scheduled publishing, retry queue publishing, atau duplicate publishing guard lintas platform.
- **Background Queue (`backend/pipeline.py`):**
  - Single worker thread untuk `sessions` (`fetch -> transcribe -> detect -> render`) dengan progres real-time via SSE.
  - *Celah untuk Upgrade:* Saat aplikasi restart, job yang sedang berjalan ditandai `error` (belum otomatis `resume` dari tahap terakhir), dan belum mencakup job campaign/QC/publishing.
