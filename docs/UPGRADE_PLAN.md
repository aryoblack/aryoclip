# Upgrade Plan — AryoClip AI Auto Clipper

Dokumen ini merinci rencana implementasi bertahap berdasarkan kondisi repository aktual (Tauri v2 desktop shell + Python FastAPI core engine + SQLite + FFmpeg + ES Module UI).

---

## Prinsip Implementasi

1. **Zero Rewrite:** Seluruh fitur existing (`sessions`, `clips`, `narrate`, `audio`, `quote_video`, `youtube`, `discovery`) dipertahankan 100%.
2. **Modular Package:** Fitur baru AI Auto Clipper ditempatkan di modul terpisah di bawah `backend/autoclipper/` (plus router `/api/autoclipper/v1/*`) agar tidak mencampur atau merusak kode pipeline lama, sambil **menggunakan kembali** `ai_providers.py`, `transcribe.py`, `render.py`, `tracking.py`, `captions.py`, `thumbnail.py`, dan `db.py`.
3. **Resumable & Async:** Semua proses berat (akuisisi, transkripsi, analisis AI, rendering, QC, publishing) berjalan asynchronous di background worker persisten SQLite yang mendukung resume saat restart, retry, dan cancel.
4. **Backward Compatible:** UI lama tetap utuh; menu baru ditambahkan secara bertahap di sidebar (`nav.js` + `index.html`).

---

## Urutan Fase Implementasi

### Fase 1 — AI Provider Abstraction & Token/Cost Monitoring
- Memperluas `ai_providers.py` (atau wrapper `backend/autoclipper/ai_provider.py`) dengan:
  - Dukungan OpenAI Whisper API (`whisper-1`) selain `faster-whisper` lokal & Groq STT.
  - Rate limiting, retry exponential backoff, timeout terkonfigurasi.
  - Pencatatan pemakaian token & estimasi biaya ke tabel `ai_usage_logs`.
- **Verifikasi:** Unit test abstraction, mock retry/rate-limit, pencatatan `ai_usage_logs`.

### Fase 2 — AI Analyzer (`backend/autoclipper/ai_analyzer.py`)
- Menggunakan kembali transkrip `transcribe.py` + timestamp segmentation.
- Ekstraksi terstruktur JSON: topik utama, hook points, storytelling arcs, analisis konteks, dan interesting moments -> disimpan ke `ai_analyses` & `ai_segments`.
- **Verifikasi:** Unit test parsing/validasi JSON & penyimpanan ke SQLite.

### Fase 3 — AI Clip Selector & Metadata Generator (`clip_selector.py`, `metadata_generator.py`)
- Scoring multi-dimensi (`hook_score`, `context_score`, `virality_score`), duplicate/overlap detection, ranking, serta configurable output limit -> disimpan ke `clip_candidates` & `ai_scoring`.
- Generator metadata: title, caption, hashtags, description, CTA, dan teks thumbnail -> disimpan ke `clip_metadata`.
- **Verifikasi:** Integration test seleksi klip & generasi metadata tanpa duplikasi.

### Fase 4 — Auto Editor Enhancements (`clip_editor.py`, `subtitle.py`)
- Re-use `render.py`, `tracking.py`, `captions.py`, `thumbnail.py`.
- Menambahkan dukungan template preset (`clip_templates`), auto-zoom opsional pada momen puncak, speaker/face tracking preset, dan integrasi thumbnail hook otomatis.
- **Verifikasi:** Render FFmpeg real 9:16 + verifikasi `ffprobe`.

### Fase 5 — Campaign Manager (`campaign.py` + UI Campaign Manager)
- CRUD campaign (`campaigns`), aturan durasi/hashtag/mention/editing (`campaign_rules`), dan sumber video (`campaign_sources`).
- Jadwal campaign & status (`draft`, `active`, `paused`, `completed`).
- **Verifikasi:** CRUD API test + integrasi Campaign -> Auto Clipping pipeline.

### Fase 6 — Quality Control (`quality_control.py`)
- Validasi otomatis sebelum publish: integritas file (`ffprobe`), kesesuaian durasi & resolusi, keberadaan track audio & subtitle, kepatuhan aturan campaign (hashtag/mention wajib), deteksi duplikat hash/konten, dan status izin/hak penggunaan sumber.
- **Verifikasi:** Unit & integration test untuk kasus lolos dan gagal QC.

### Fase 7 — Publishing Center (`publishing.py` + UI Publishing Center)
- Abstraksi publisher multi-platform: YouTube (re-use `routers/youtube.py`), TikTok (Official Content Posting API), Instagram (Official Graph API Reels).
- OAuth state management (`publishing_accounts` — token disimpan di `keys.py`/keyring, bukan plaintext di DB), scheduled publishing (`publishing_jobs`), retry, log (`publishing_logs`), dan duplicate publishing guard.
- **Verifikasi:** Integration test antrean publish, retry, dan proteksi duplikat dengan mock API resmi.

### Fase 8 — Analytics & Earnings Tracker (`analytics.py`, `earnings.py` + UI)
- Sinkronisasi metrik (`clip_analytics`: views, likes, comments, shares) dari API platform.
- Agregasi performa campaign, pelacakan estimasi pendapatan (`earnings`), dan perbandingan terhadap biaya pemakaian AI (`ai_usage_logs`).
- **Verifikasi:** Test agregasi metrik & laporan biaya vs pendapatan.
