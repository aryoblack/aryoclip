# Migration & Phased Execution Plan — Klipku to AryoClip

Dokumen ini merumuskan strategi transisi bertahap dari repository hasil fork **Klipku** menjadi **AryoClip (AI-Powered Video Clipping Studio)** oleh **Aryo Coding**, sesuai urutan prioritas:

> **PRESERVE FUNCTIONALITY → LICENSE COMPLIANCE → SECURITY → STABILITY → REFACTORING → UI/UX → NEW FEATURES**

---

## 1. Backward Compatibility & Non-Destructive Migration Principles

1. **Zero Data Loss untuk Pengguna Eksisting:**
   - Skema SQLite existing (`sessions`, `transcripts`, `clips`, `caption_styles`, `crop_tracks`, `settings`, `export_revisions`, `export_jobs`) **tetap dipertahankan**.
   - Penambahan konsep *Projects* dan *Export History* dilakukan melalui migrasi aditif (`ALTER TABLE` / tabel relasi tambahan atau *view/mapping* di atas `sessions` dan `export_jobs`) tanpa menghapus atau mengubah arti kolom lama.
2. **Transisi Path Data & Keyring yang Aman:**
   - Saat rebranding ke `AryoClip`, aplikasi menggunakan direktori data baru `%APPDATA%\AryoClip` (atau migrasikan/baca otomatis dari `%APPDATA%\Klipku` bila `%APPDATA%\AryoClip\aryoclip.db` belum ada dan user lama melakukan upgrade).
   - Pembacaan API key di `keys.py` menggunakan service `"AryoClip"` dengan fallback baca satu arah dari `"Klipku"` agar pengguna yang sudah menyimpan API key tidak perlu mengisi ulang.
   - Header token internal mendukung `X-AryoClip-Token` (dengan kompatibilitas transisi internal antara UI & backend).
3. **Hot-Patch & Release Namespace:**
   - Aset rilis dan hot-patch diubah menjadi `AryoClip-Setup-<ver>-win-x64.exe`, `AryoClip-<ver>-mac-<arch>.dmg`, dan `AryoClip-Patch-<ver>.zip` yang mengarah ke repository GitHub Aryo Coding (`aryoblack/klipku` atau repo baru bila nanti dipindahkan).

---

## 2. Execution Roadmap (Phases 2 – 7)

```mermaid
flowchart TD
    P1["PHASE 1: Discovery & Audit (DONE)\n6 dokumen audit, baseline test, temuan lisensi & security"]
    P2["PHASE 2: License Compliance & Rebranding\n• LICENSE (MIT + creative273 attribution)\n• THIRD-PARTY-NOTICES.md + OFL fonts\n• Identitas AryoClip + Deep Teal #115E59"]
    P3["PHASE 3: Stability Fixes & Modular Refactoring\n• Fix db.close() (WinError 32) & loudnorm short/silent audio\n• Pecah server.py -> routers/\n• AIProviderInterface + structured logging"]
    P4["PHASE 4: Security Hardening\n• Electron IPC path & navigation guards\n• Web file_path isolation & compare_digest\n• Secret redaction, SECURITY.md, .env.example"]
    P5["PHASE 5: Modern Creative Studio UI/UX\n• Deep Teal Studio theme (dark/light neutral surfaces)\n• Dashboard, Queue View, Project Workspace, Accessible Controls"]
    P6["PHASE 6: New Feature Development\n• OpenAI provider + AI Highlight enhancements\n• Remove Silence & Padding\n• VTT export + Subtitle timing/keyword studio\n• Social Media Presets + Custom Resolution"]
    P7["PHASE 7: QA, Documentation & Release Preparation\n• Full docs/ suite + CHANGELOG + CONTRIBUTING\n• GitHub templates & CI workflow\n• Full regression & build verification"]

    P1 --> P2 --> P3 --> P4 --> P5 --> P6 --> P7
```

---

## 3. Detailed Breakdown per Phase

### PHASE 2 — License Compliance & Rebranding (`AryoClip`)
- **License & Attribution:**
  - Buat `LICENSE` (MIT License dengan copyright original `creative273` + modifikasi `Aryo Coding`, setelah konfirmasi lisensi upstream).
  - Buat `THIRD-PARTY-NOTICES.md` lengkap (termasuk pemberitahuan GPLv3 untuk binary FFmpeg dan lisensi font SIL OFL).
  - Lengkapi unduhan `OFL.txt` untuk semua font di `scripts/fetch-engine.ps1` dan `scripts/fetch-engine.sh`.
  - Tambahkan bagian `## Credits & Attribution` pada `README.md` sesuai spesifikasi.
- **Product Identity & Visual Rebranding:**
  - Ubah identitas produk menjadi **AryoClip** (*AI-Powered Video Clipping Studio*) oleh **Aryo Coding** di `package.json` (`appId: com.aryocoding.aryoclip`, `productName: AryoClip`), `electron/main.js`, `backend/config.py`, `backend/app_update.py`, `scripts/build-patch.py`, `Dockerfile`, `compose.yaml`, dan `ui/`.
  - Buat aset ikon baru **AryoClip** (`build/icon.svg`, `build/icon.png`, `ui/assets/logo-mark.svg`, `ui/assets/icon-64.png`) dengan palet **Deep Teal (`#115E59`)** — tanpa warna ungu.
  - Terapkan migrasi fallback aman untuk data/keyring lama sehingga fitur existing tetap berjalan mulus.

### PHASE 3 — Stability Fixes & Architecture Refactoring
- **Immediate Stability Fixes (dari Temuan Audit Phase 1):**
  - Tambahkan `db.close()` / manajemen koneksi bersih di `backend/db.py` agar `test_export_variants.py`, `test_gaming_legacy_cache.py`, dan `test_preview_tracking.py` lulus 100% tanpa `WinError 32` di Windows.
  - Perbaiki penerapan `loudnorm` di `backend/render.py` agar menjaga durasi presisi pada klip pendek (`test_source_geometry.py`) dan aman pada input audio hening.
- **Backend Modularization (Tanpa Mengubah Kontrak Endpoint):**
  - Pisahkan `backend/server.py` ke paket `backend/routers/` (`system.py`, `settings.py`, `sessions.py`, `clips.py`, `styles.py`) sambil mempertahankan `server.app` sebagai entrypoint utama.
  - Bangun `backend/ai_providers.py` (`AIProviderInterface`) untuk memisahkan logika spesifik provider (`Groq`, `Gemini`, `OpenAI`, `OpenRouter`, `Local/Custom`), manajemen timeout, validasi, dan error handling.
  - Tambahkan *structured logging* terpusat dan anotasi tipe (*type hints*) yang konsisten.

### PHASE 4 — Security Hardening
- Perketat `electron/main.js`: validasi path pada `shell:openPath` / `shell:showItem`, blokir navigasi eksternal pada `BrowserWindow` (`will-navigate`, `setWindowOpenHandler`).
- Perketat `backend/server.py` & `backend/web.py`: `secrets.compare_digest`, isolasi `file_path` lokal saat `WEB=1`, whitelist font di `/fonts/{name}`, batas ukuran JSON body, dan redaksi rahasia pada error/log.
- Tambahkan `HEALTHCHECK` di `Dockerfile` & `compose.yaml`, jalankan `npm audit fix` (non-breaking), serta buat `SECURITY.md` dan `.env.example`.
- Tambahkan suite test keamanan otomatis (`scripts/test_security.py`) dan perbarui `backend/test_audit_stability.py` agar dapat berjalan dengan `unittest` standar tanpa ketergantungan eksternal yang absen di bundel.

### PHASE 5 — UI/UX Redesign (Modern Creative Studio)
- Terapkan sistem desain **AryoClip Studio** berbasis **Deep Teal (`#115E59`)**, *Warm Neutral* / *High-contrast Neutral Surfaces*, tipografi bersih, tanpa warna ungu dan tanpa gradien berlebihan.
- Sediakan struktur navigasi studio yang jelas:
  1. **Dashboard:** Statistik proyek, total klip jadi, antrean aktif, ekspor terbaru, dan *Quick Actions*.
  2. **New Project / Import:** Input URL tunggal, file lokal, atau batch + Social Media Presets.
  3. **Processing Queue:** Pantau semua job yang sedang berjalan/menunggu, progress per item, cancel, retry, dan buka hasil.
  4. **Project Workspace & Timeline/Subtitle Studio:** Galeri klip proyek, AI highlight panel (skor & alasan), video preview, timeline trim/kompilasi, dan subtitle editor.
  5. **Projects (History) & Exports:** Daftar proyek, pencarian, buka ulang, hapus, dan riwayat ekspor.
  6. **Settings & About:** Konfigurasi AI Providers, Transkripsi, Hardware/Audio, Watermark, BGM, Update, serta informasi lisensi & atribusi AryoClip.

### PHASE 6 — Incremental New Feature Development
1. **AI Provider Expansion:** Tambah provider resmi **OpenAI** di atas `AIProviderInterface`.
2. **Smart Clip Generation:** Tambah kontrol *Minimum/Maximum Clip Length*, *Configurable Start/End Padding* (detik), dan *Remove Silence* opsional (deteksi jeda hening panjang via FFmpeg `silencedetect` / transkrip gap).
3. **Smart Subtitle Studio:** Tambah ekspor **WebVTT (`.vtt`)**, penyesuaian geser waktu (*timing offset / per-phrase timing tweak*), dan *Keyword Highlight*.
4. **Social Media Presets & Custom Resolution:** Preset 1-klik untuk **TikTok (9:16)**, **Instagram Reels (9:16)**, **YouTube Shorts (9:16)**, **YouTube Landscape (16:9)**, **Feed Square (1:1)**, serta opsi **Custom Resolution (W×H genap)**.
5. **Project Management Enhancements:** Rename proyek, catatan proyek, dan daftar riwayat ekspor lintas sesi.

### PHASE 7 — Documentation, CI/CD & Release Preparation
- Lengkapi seluruh dokumentasi open-source (`README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, serta `docs/INSTALLATION.md`, `DEVELOPMENT.md`, `API.md`, `DATABASE.md`, `AI_PROVIDERS.md`, `DOCKER_DEPLOYMENT.md`, `TROUBLESHOOTING.md`, `LICENSE_COMPLIANCE.md`, `ROADMAP.md`, `MIGRATION_GUIDE.md`).
- Buat `.github/ISSUE_TEMPLATE/` (bug report & feature request), `PULL_REQUEST_TEMPLATE.md`, dan perbarui `.github/workflows/build.yml` (lint, automated test suite penuh, build AryoClip).
- Jalankan verifikasi build akhir dan susun **Release Checklist** tanpa melakukan `git push` atau publish otomatis sebelum instruksi eksplisit maintainer.
