# Phase 1 Discovery & Initial Audit Report — AryoClip (Fork of Klipku)

**Date:** 2026-12-02  
**Project Target:** AryoClip — AI-Powered Video Clipping Studio  
**Organization:** Aryo Coding  
**Upstream Source:** `https://github.com/creative273/klipku`  
**Active Repository:** `https://github.com/aryoblack/klipku.git` (`main`)

---

## 1. Executive Summary

Repository ini merupakan aplikasi pemotong video otomatis berbasis AI (*desktop-first* dengan Electron + Python FastAPI lokal, serta mode Web Lokal via Docker). Fondasi teknisnya tergolong sangat rapi, ringan, dan minim dependensi eksternal:
- **Desktop Shell:** Electron (`45.5.0`) dengan `contextIsolation: true` dan `nodeIntegration: false`.
- **Backend:** FastAPI (`0.115.6`) + Uvicorn (`0.34.0`) di `127.0.0.1` menggunakan port acak dan token sesi acak (`X-Klipku-Token`).
- **Database:** SQLite lokal (`WAL` mode, `foreign_keys = ON`) dengan migrasi inkremental non-destruktif (`db._migrate`).
- **Media & AI Pipeline:** `yt-dlp` + `deno` (fetch), Groq Whisper / `faster-whisper` (transcribe), OpenAI-compatible LLM providers (detect & translate), OpenCV YuNet ONNX (face/shot tracking), dan single-pass `ffmpeg` + `libass` (render).
- **Frontend:** Vanilla HTML/CSS + Native ES Modules (`ui/js/*.js`).

Sebelum masuk ke **Phase 2 (Rebranding ke AryoClip)** dan fase selanjutnya, audit ini mendokumentasikan kondisi aktual kode, hasil eksekusi seluruh test suite, temuan lisensi (**termasuk blocker lisensi yang wajib diperhatikan**), temuan keamanan, serta rencana migrasi bertahap.

---

## 2. Critical License & Distribution Findings

> [!WARNING]
> **Temuan Lisensi Upstream (`LICENSE` File Tidak Ditemukan):**
> 1. Pada root repository maupun riwayat Git (`git log --all --full-history -- "*LICENSE*"`), **tidak ditemukan file `LICENSE`**, dan `package.json` tidak memiliki field `"license"`.
> 2. Meskipun `README.md` menyebutkan *"aplikasi ini gratis & open-source"*, ketiadaan file `LICENSE` eksplisit dari `creative273/klipku` secara hukum hak cipta default berarti lisensi formal belum dideklarasikan di dalam repo.
> 3. **Tindakan yang Direkomendasikan sebelum Rilis Publik:** Pastikan halaman GitHub upstream `creative273/klipku` benar-benar mencantumkan MIT License (atau konfirmasi tertulis dari `creative273`), lalu salin copyright notice asli ke `LICENSE` dengan atribusi penuh kepada `creative273` sesuai ketentuan Bagian 3 Master Prompt.

> [!IMPORTANT]
> **Kewajiban Copyleft Komponen Binary Pihak Ketiga (`FFmpeg`):**
> - Script build Windows (`scripts/fetch-engine.ps1`) mengunduh `ffmpeg-7.1-essentials_build` dari `GyanD/codexffmpeg` yang dikompilasi dengan flag `--enable-gpl --enable-version3 --enable-libx264` (**GPLv3**).
> - Script build macOS (`scripts/fetch-engine.sh`) mengunduh `eugeneware/ffmpeg-static` (`b6.1.1`), yang juga memuat komponen GPL.
> - **Implikasi Distribusi:** Kode sumber AryoClip sendiri dapat dilisensikan di bawah **MIT License**, namun jika mendistribusikan installer bundel (`.exe`/`.dmg`) yang menyertakan binary FFmpeg berlisensi GPLv3, paket rilis wajib menyertakan `THIRD-PARTY-NOTICES.md`, teks lisensi GPLv3 untuk FFmpeg, dan tautan ke source code FFmpeg yang digunakan (atau beralih ke build FFmpeg LGPL bila ingin menghindari kewajiban GPL pada paket bundel).

---

## 3. Baseline Test Suite Execution Results

Seluruh test yang ada di repository telah dijalankan menggunakan interpreter bundel `.\engine\python\python.exe` dan `node`:

| Test Suite | Command | Status | Catatan Aktual |
| :--- | :--- | :---: | :--- |
| `scripts/smoke_pipeline.py` | `python scripts/smoke_pipeline.py $TEMP` | **PASS** | Render ke-5 format (`face916`, `gaming916`, `blurbg916`, `square`, `landscape`), token check (200/401), dan pembatalan sesi lulus. |
| `scripts/test_format_contract.py` | `python scripts/test_format_contract.py` | **PASS** | 8/8 unit test kontrak geometri & format lulus. |
| `scripts/test_timeline.py` | `python scripts/test_timeline.py` | **PASS** | Pemetaan timeline segmen & hook lulus. |
| `scripts/test_timeline_player.js` | `node --test scripts/test_timeline_player.js` | **PASS** | 2/2 test sinkronisasi seek & cut player UI lulus. |
| `scripts/test_fase1.py` | `python scripts/test_fase1.py` | **PASS** | `hwaccel`, `build_srt` multi-segmen, custom LLM provider, dan route subtitle/social-caption lulus. |
| `scripts/test_fase2.py` | `python scripts/test_fase2.py` | **PASS** | Animasi ASS `pop`/`bounce` dan render BGM `sidechaincompress` lulus. |
| `scripts/test_fase3.py` | `python scripts/test_fase3.py` | **PASS** | Smooth panning keyframes, ekspresi `crop` dinamis FFmpeg, dan `POST /sessions/batch` lulus. |
| `scripts/test_source_geometry.py` | `python scripts/test_source_geometry.py` | **FAIL (1/2)** | `test_rotated_anamorphic_audio_video`: durasi output `0.896s` vs ekspektasi `1.0s ± 0.1s` (selisih `0.104s`) akibat lookahead filter `loudnorm` pada klip sintetis 1 detik dengan flag `-shortest`. |
| `scripts/test_export_variants.py` | `python scripts/test_export_variants.py` | **ERROR (Teardown)** | Logika test berjalan, namun gagal saat `TemporaryDirectory.cleanup()` di Windows (`WinError 32`) karena `db._local.conn` belum menyediakan fungsi `close()` untuk melepas file SQLite. |
| `scripts/test_gaming_legacy_cache.py` | `python scripts/test_gaming_legacy_cache.py` | **ERROR (Teardown)** | Sama: `WinError 32` pada `TemporaryDirectory.cleanup()` di Windows karena koneksi SQLite thread-local masih terbuka. |
| `scripts/test_preview_tracking.py` | `python scripts/test_preview_tracking.py` | **ERROR (Teardown)** | Sama: `WinError 32` pada `tearDown` di Windows karena koneksi SQLite thread-local masih terbuka. |
| `backend/test_audit_stability.py` | `python backend/test_audit_stability.py` | **SKIPPED (Missing Dev Dep)** | Membutuhkan paket `pytest` yang belum didefinisikan di `requirements-dev.txt`. |

---

## 4. Technical & Architectural Observations

1. **Kekuatan Arsitektur Existing:**
   - Satu worker antrean terpusat (`backend/pipeline.py`) menjaga penggunaan CPU tetap terkendali di laptop standar dan dipakai bersama oleh render sesi utama maupun ekspor multi-varian (`backend/variants.py`).
   - Ekspor multi-varian sudah menggunakan *immutable revision snapshot* (`export_revisions`), mencegah *race condition* ketika pengguna mengedit klip saat ekspor berjalan.
   - Subprocess eksekusi media (`backend/proc.py`) selalu menggunakan array argumen (`shell=False`), bebas dari *shell command injection*.
   - Penyimpanan kredensial desktop sudah memakai OS Keychain / Windows Credential Manager (`keyring`).

2. **Kelemahan & Hutang Teknis yang Teridentifikasi:**
   - **Manajemen Koneksi SQLite (`backend/db.py`):** Tidak memiliki `close()` / `close_all()` sehingga memicu file lock `WinError 32` pada test Windows dan saat ingin mereset/memindahkan DB.
   - **Filter `loudnorm` pada Klip Sangat Pendek / Audio Hening (`backend/render.py`):** `loudnorm` tanpa `apad` memotong ~104ms di akhir stream pendek dengan `-shortest`, dan dapat gagal pada input audio murni hening (`anullsrc`).
   - **Monolitik API Router (`backend/server.py`):** Lebih dari 1.300 baris dalam satu file; sebaiknya dipecah ke FastAPI `APIRouter` modular (seperti pola yang sudah dimulai pada `variants.py`) tanpa mengubah kontrak URL existing.
   - **Abstraksi AI Provider (`backend/detect.py`):** Saat ini masih diasumsikan seluruh provider identik dengan OpenAI Chat Completions di dalam satu fungsi `chat()`. Perlu dirapikan ke layer `AIProviderInterface` agar mendukung provider masa depan (termasuk OpenAI resmi, Gemini native/OpenAI-compat, Groq, OpenRouter, dan Local AI) dengan timeout & error handling terstandar.
   - **Validasi IPC Electron (`electron/main.js`):** Handler `shell:openPath` dan `shell:showItem` menerima path string langsung dari renderer tanpa memvalidasi bahwa path berada di dalam `output_dir` atau folder yang diizinkan.
   - **Hardcoded Path & Nama "Klipku":** Nama folder `%APPDATA%\Klipku`, `Videos\Klipku`, service keyring `"Klipku"`, header `X-Klipku-Token`, env `KLIPKU_*`, dan nama aset patch `Klipku-Patch-*.zip` tersebar di `electron/main.js`, `backend/config.py`, `backend/keys.py`, `backend/app_update.py`, dan `ui/js/`. Saat rebranding ke **AryoClip**, perlu strategi migrasi/fallback yang hati-hati agar data pengguna lama tidak hilang.

---

## 5. Readiness & Phase 1 Status

- **Phase 1 Status:** **DONE**
- **Blocker untuk Distribusi Publik (bukan blocker pengembangan lokal):** Konfirmasi lisensi MIT pada repository asal `creative273/klipku` dan pencantuman `THIRD-PARTY-NOTICES.md` (khususnya atribusi GPLv3 FFmpeg).
- **Rekomendasi Langkah Berikutnya:** Memperbaiki 2 temuan regresi kecil (`db.close()` untuk Windows lock & `loudnorm` duration/silence handling) bersamaan atau tepat sebelum memulai **Phase 2 (Rebranding ke AryoClip)**.
