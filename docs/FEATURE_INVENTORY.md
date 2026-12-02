# Feature Inventory — Baseline Klipku Menuju AryoClip

Setiap fitur existing dicatat berdasarkan inspeksi kode sumber dan hasil pengujian aktual dengan status standar:
- **Working** — Berfungsi penuh dan terverifikasi lewat kode & test.
- **Partially Working** — Berfungsi pada jalur utama namun memiliki batasan/regresi spesifik yang ditemukan saat audit.
- **Broken** — Gagal berjalan sesuai spesifikasi.
- **Deprecated** — Sudah digantikan dan tidak lagi dipakai.
- **Needs Verification** — Implementasi tersedia di kode namun membutuhkan pengujian pada environment/platform eksternal (misal macOS fisik, GPU spesifik, atau akun live).

---

## 1. Core Feature Preservation Matrix

| # | Fitur | Lokasi Kode Utama | Status | Catatan Teknis & Bukti Verifikasi |
| :- | :--- | :--- | :---: | :--- |
| 1 | **Import Video Lokal (Drag & Drop / File Picker)** | `electron/main.js`, `ui/js/create.js`, `backend/web.py`, `backend/proc.py` | **Working** | Mendukung `.mp4`, `.mov`, `.mkv`, `.webm`, `.m4v`, `.avi`. Mode Web mendukung upload streaming s.d. 4 GB. Koreksi rotasi metadata & SAR sudah aktif di `proc.display_size()`. |
| 2 | **Download Video via URL (`yt-dlp` + `deno`)** | `backend/fetch.py`, `backend/ytdlp_update.py` | **Working** | Mendukung YouTube, TikTok, Instagram, ekstraksi grafik *Most Replayed (Heatmap)* YouTube, selector track bahasa audio, serta update `yt-dlp` dari dalam app. |
| 3 | **Dukungan Cookies YouTube (File & Browser)** | `backend/fetch.py`, `backend/server.py`, `ui/js/settings.js` | **Working** | Mendukung validasi Netscape `cookies.txt` dan pembacaan cookies browser (`firefox`, `chrome`, `edge`, `brave`, `opera`, `safari`) beserta pesan error ramah untuk DPAPI/lock. |
| 4 | **Video Transcription — Online (Groq Whisper)** | `backend/transcribe.py` | **Working** | Ekstraksi chunk MP3 20 menit (16 kHz mono 32 kbps) ke `whisper-large-v3-turbo` dengan timestamp per kata dan auto-retry HTTP 429. |
| 5 | **Video Transcription — Offline (`faster-whisper`)** | `backend/whisper_local.py` | **Working** | Unduh model HuggingFace (`small`, `turbo`) ke `%APPDATA%` dengan verifikasi ukuran file; mendukung `cpu` (`int8`) dan `cuda` (`float16`) dengan fallback ke CPU. |
| 6 | **AI Highlight Detection & Scoring** | `backend/detect.py` | **Working** | Memecah transkrip per window kata sesuai provider, memadukan *YouTube Heatmap*, memberi skor `Hook · Flow · Value`, judul AIDA, alasan pemilihan, dan `social_caption`. |
| 7 | **Mode Fokus Momen (Custom Prompt) & Kompilasi (1 Klip)** | `backend/detect.py`, `backend/render.py`, `ui/js/editor.js` | **Working** | Menjahit banyak potongan singkat (`segments`) sepanjang video menjadi 1 klip utuh dengan crossfade audio mikro (`afade` 20 ms). |
| 8 | **Mode Hook 5 Detik di Depan (`hook_clip_on`)** | `backend/detect.py`, `backend/render.py`, `ui/js/editor.js` | **Working** | Menaruh puncak klimaks (`peak_s`) di 5 detik pertama lalu menyambung cerita utama klip. Teruji di `test_timeline.py` & `test_timeline_player.js`. |
| 9 | **Face Detection, Shot Cut & Speaker Tracking** | `backend/tracking.py` | **Working** | OpenCV YuNet ONNX @ 8 fps, deteksi cut HSV + pixel diff dengan *frame-accurate cut refinement*, auto split 2 pembicara atas-bawah, smooth panning (`_smooth_pan`), dan skor aktivitas pembicara. |
| 10 | **5 Format Video & Framing Per-Format** | `backend/render.py`, `ui/js/editor.js` | **Working** | `face916`, `gaming916` (Auto Facecam + Manual Crop 2 kotak), `blurbg916`, `square` (`1:1`), `landscape` (`16:9`), beserta mode `auto`/`fit`/`fill`, zoom, warna latar solid/blur, dan shot override. Teruji di `smoke_pipeline.py` & `test_format_contract.py`. |
| 11 | **Automatic Subtitle Generation & Styling (`libass`)** | `backend/captions.py`, `backend/styles.py` | **Working** | 6 preset bawaan + preset kustom user, highlight warna per kata aktif, animasi `pop`/`bounce`, overlay judul hook 3 detik awal, dan watermark teks/logo. |
| 12 | **Subtitle Editing & AI Translation** | `backend/translate.py`, `ui/js/editor.js` | **Working** | Edit per kata (`caption_overrides`), klik kata untuk seek video, serta terjemahan kontekstual per frasa ke `id`, `en`, `ms`, `ja`, `ko`. |
| 13 | **Export Subtitle Terpisah (`.srt` & `.ass`)** | `backend/captions.py`, `backend/server.py` | **Working** | Endpoint `GET /clips/{cid}/subtitle?fmt=srt|ass` sinkron dengan trim, hook, dan kompilasi. Teruji di `test_fase1.py`. |
| 14 | **Video Preview & Cek Frame Render FFmpeg** | `backend/render.py` (`render_preview`), `ui/js/editor.js` | **Working** | Canvas live preview mengikuti layout + endpoint `/clips/{cid}/preview` yang merender 1 frame JPEG aktual dengan `libass` & watermark, termasuk analisis wajah on-demand terbatas (maks 120 dtk / timeout 12 dtk). |
| 15 | **Multi-Variant Clip Export** | `backend/variants.py`, `ui/js/exports.js` | **Working** | Antrean ekspor beberapa kombinasi format × resolusi (`720p`, `1080p`, `2k`, `4k`) dari revisi klip *immutable*, lengkap dengan progress, cancel, retry, dan download. |
| 16 | **Audio Normalization (`loudnorm`) & BGM Auto-Ducking** | `backend/render.py`, `ui/js/settings.js` | **Partially Working** | Berfungsi baik pada klip normal (`test_fase2.py` & `smoke_pipeline.py` lulus), namun pada klip uji sangat pendek (1 detik di `test_source_geometry.py`) `loudnorm` memotong ~104ms durasi akhir, dan gagal jika track audio 100% hening (`anullsrc`). Perlu perbaikan kecil di Phase 3/4. |
| 17 | **GPU Hardware Encoding (`hwaccel.py`)** | `backend/hwaccel.py`, `backend/render.py` | **Needs Verification** | Logika probe & fallback ke CPU (`libx264`) lulus di mesin uji CPU (`test_fase1.py`), namun akselerasi nyata `nvenc` / `qsv` / `amf` / `videotoolbox` perlu diverifikasi pada mesin dengan GPU fisik masing-masing. |
| 18 | **Batch URL / File Queue** | `backend/server.py` (`/sessions/batch`), `ui/js/create.js` | **Partially Working** | Antrean multi-URL & multi-file sudah berjalan di backend worker dan UI `Buat klip` (`test_fase3.py` lulus), namun belum memiliki halaman khusus **Processing Queue** dengan kontrol per-item (retry/cancel/reorder individual di satu tampilan antrean). |
| 19 | **Session / Video History** | `backend/server.py`, `ui/js/session.js` | **Working** | Daftar riwayat sesi, jumlah klip selesai, thumbnail cover, buka ulang sesi, render ulang semua, dan hapus sesi. |
| 20 | **AI Provider Settings (Groq, Gemini, OpenRouter, Custom/Local)** | `backend/config.py`, `backend/keys.py`, `ui/js/settings.js` | **Working** | Simpan key di OS Keyring, tes koneksi, muat daftar model dinamis dari `/models`, serta dukungan endpoint lokal/custom (Ollama, LM Studio, 9Router) tanpa API key wajib. *(Provider OpenAI resmi belum terdaftar sebagai entri tersendiri).* |
| 21 | **In-App Auto-Updater (Hot-Patch & Full Installer)** | `backend/app_update.py`, `electron/main.js`, `scripts/build-patch.py` | **Working** | Verifikasi SHA256 wajib, hot-patch ~150 KB tanpa installer, dan auto-rollback di Electron bila backend crash dalam 5 detik pertama. |
| 22 | **Docker Local Web Deployment** | `Dockerfile`, `compose.yaml`, `backend/web.py` | **Working** | Container non-root (`uid 10001`), port loopback `127.0.0.1:8765`, perlindungan `TrustedHostMiddleware` & token acak per container start. |
| 23 | **macOS Build & Packaging (`arm64` / `x64`)** | `scripts/fetch-engine.sh`, `.github/workflows/build.yml` | **Needs Verification** | Workflow CI tersedia untuk `macos-15` dan `macos-15-intel`, perlu diverifikasi ulang setelah rebranding ke AryoClip. |

---

## 2. Gap Analysis Terhadap Target Fitur Baru AryoClip

Fitur dalam Master Prompt yang **belum ada** dan akan dibangun pada **Phase 5 & Phase 6**:
1. **Dashboard Studio:** Ringkasan total proyek, total klip, proyek terbaru, antrean aktif, riwayat ekspor terbaru, dan *quick actions*.
2. **Dedicated Processing Queue View:** Manajemen antrean multi-video secara visual (progress per video, cancel/retry individual, lompat ke hasil).
3. **Project Management Terstruktur:** Pengelolaan proyek (rename, catatan, daftar ekspor lintas klip, filter/pencarian proyek) di atas skema database yang kompatibel mundur.
4. **AI Provider Abstraction (`AIProviderInterface`) + Native OpenAI Entry:** Penambahan provider **OpenAI** eksplisit dan standarisasi interface provider di backend.
5. **Smart Clip & Subtitle Enhancements:**
   - Ekspor subtitle format **WebVTT (`.vtt`)** (saat ini baru `.srt` dan `.ass`).
   - Penyesuaian timing subtitle (*timing adjustment* per baris/kata di UI) & highlight kata kunci penting.
   - Opsi *Remove Silence* & *Configurable Padding* awal/akhir klip.
   - **Social Media Presets** siap pakai (TikTok 9:16, Instagram Reels 9:16, YouTube Shorts 9:16, YouTube Landscape 16:9, Square 1:1, dan Custom Resolution).
