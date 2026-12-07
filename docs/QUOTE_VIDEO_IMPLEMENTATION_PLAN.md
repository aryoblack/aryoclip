# Implementation Plan — AI Quote Video Generator

## Tahapan Eksekusi
1. **Tahap 1 — Repository Audit & Dokumentasi (`DONE`):**
   - Audit struktur `src-tauri/`, `backend/`, `ui/`, dan membuat 5 dokumen spesifikasi di `docs/QUOTE_VIDEO_*.md`.
2. **Tahap 2 — Database & Provider Abstractions:**
   - Buat `backend/quote_video/quote_schema.sql` dan integrasikan inisialisasi non-destruktif di `backend/db.py`.
   - Buat `backend/quote_video/providers.py` (`LLMProvider`, `TTSProvider`, `VisualProvider`, `RenderProvider`).
3. **Tahap 3 — Niche, Quote, Script & Storyboard:**
   - Buat `backend/quote_video/niches.py` (11 default niches + CRUD custom).
   - Buat `backend/quote_video/generator.py` (quote variations, script, storyboard dengan validasi JSON + retry + fallback lokal).
4. **Tahap 4 — Visual Asset Manager, Voice-over, Subtitle & Templates:**
   - Buat `backend/quote_video/assets.py` (upload/validasi aset JPG/PNG/WebP/MP4/MP3/WAV + metadata lisensi).
   - Buat `backend/quote_video/templates.py` (7 template bawaan: Cinematic, Minimalist, Dark Aesthetic, Nature, Luxury, Motivational, Emotional).
5. **Tahap 5 — FFmpeg Render Engine & Persistent Background Queue:**
   - Buat `backend/quote_video/renderer.py` (background worker berbasis SQLite `render_jobs`, cancel/retry, ken burns zoom/pan, blur/dark overlay, voice+BGM ducking, ASS subtitle, output MP4 `1080x1920` / `720x1280` / `1080x1080` / `1920x1080`).
6. **Tahap 6 — FastAPI Router (`/api/quote-video/v1`) & UI Studio:**
   - Buat `backend/routers/quote_video.py` dan mount di `backend/server.py`.
   - Tambahkan tampilan **AI Quote Video** (6-step wizard: Content Setup → Quote & Script → Visual → Audio → Subtitle → Preview & Render) + **My Projects** / **Media Library** / **Templates** di `ui/index.html` dan `ui/js/quote_video.js`.
7. **Tahap 7 — Testing, Regression & Dokumentasi:**
   - Buat `scripts/test_quote_video.py` (unit, integration, DB migration, real FFmpeg MP4 render, dan regression suite).
   - Sinkronkan `backend/` -> `engine/backend/` dan jalankan seluruh test.
