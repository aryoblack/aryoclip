<div align="center">
  <img src="build/icon.png" alt="AryoClip Logo" width="112" height="112" />
  <h1>AryoClip</h1>
  <p>
    <strong>AI-Powered Video Clipping Studio</strong><br/>
    Ubah video panjang menjadi klip pendek siap upload (TikTok, Instagram Reels, YouTube Shorts) secara lokal dengan AI.<br/>
    <sub>An Open Source Initiative by <strong>Aryo Coding</strong> · MIT Licensed</sub>
  </p>

  <p>
    <a href="https://github.com/aryoblack/aryoclip/releases/latest">
      <img src="https://img.shields.io/badge/Download-Windows%20x64-115E59?style=for-the-badge&logo=windows&logoColor=white" alt="Download Windows x64" />
    </a>
    <a href="https://github.com/aryoblack/aryoclip/releases/latest">
      <img src="https://img.shields.io/badge/Download-macOS%20arm64%20%2F%20x64-0F172A?style=for-the-badge&logo=apple&logoColor=white" alt="Download macOS" />
    </a>
    <a href="https://www.youtube.com/@aryocoding?sub_confirmation=1">
      <img src="https://img.shields.io/badge/YouTube-@aryocoding-EF4444?style=for-the-badge&logo=youtube&logoColor=white" alt="Subscribe YouTube @aryocoding" />
    </a>
    <a href="https://saweria.co/aryocoding">
      <img src="https://img.shields.io/badge/Dukung-Saweria-14B8A6?style=for-the-badge&logo=buymeacoffee&logoColor=white" alt="Dukung via Saweria" />
    </a>
  </p>

  <p>
    <img src="https://img.shields.io/badge/License-MIT-115E59?style=flat-square" alt="MIT License" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20%7C%20macOS%20%7C%20Docker-0D9488?style=flat-square" alt="Platforms" />
    <img src="https://img.shields.io/badge/AI-Groq%20%7C%20Gemini%20%7C%20OpenRouter%20%7C%20Local%20LLM-14B8A6?style=flat-square" alt="AI Providers" />
  </p>
</div>

<br/>

<p align="center">
  <img src="docs/screenshots/buat-klip.png" alt="AryoClip Studio Interface" width="92%" />
</p>

---

## Tentang AryoClip

**AryoClip** adalah aplikasi studio pemotong video berbasis AI yang berjalan lokal di komputer pengguna (Windows, macOS, atau container Web Lokal via Docker) tanpa biaya langganan dan tanpa watermark paksa.

### Fitur Utama Saat Ini
- **Import Fleksibel & Mode Batch:** Tempel link YouTube/TikTok/Instagram (`yt-dlp` + dukungan Cookies) dengan antrean multi-link (*Batch Mode*), atau tarik langsung file video lokal (`MP4`, `MOV`, `MKV`, `WEBM`, `AVI`).
- **AI Highlight + YouTube Most Replayed Heatmap:** Menggabungkan analisis LLM dengan data grafik *Most Replayed* YouTube untuk memilih momen utuh, memberi skor **Hook · Flow · Value**, judul hook AIDA, serta **Caption Sosmed + Hashtag** otomatis.
- **Mode Fokus Momen, Kompilasi & Hook 5 Detik:** Cari topik spesifik lewat prompt, jahit otomatis banyak potongan menjadi 1 video kompilasi, atau taruh 5 detik klimaks di awal klip.
- **Transkripsi Online & 100% Offline:** Gunakan **Groq Whisper** super cepat atau jalankan **Faster-Whisper** lokal di CPU maupun **GPU CUDA** tanpa internet.
- **Dukungan Provider AI Cloud & Lokal:** Mendukung **Groq**, **Google Gemini**, **OpenRouter**, serta endpoint lokal/custom (**Ollama**, **LM Studio**, **9Router**).
- **5 Format Video, Smooth Panning & Active Speaker:** Mendukung `Face 9:16` (auto-follow, dynamic smooth panning, split 2 pembicara), `Gaming 9:16` (auto facecam & manual 2-box crop), `Blur BG 9:16`, `Square 1:1`, dan `Landscape 16:9` hingga resolusi **4K**, termasuk ekspor multi-varian sekaligus.
- **Subtitle Studio & Ekspor Terpisah:** Word-by-word highlight (`libass`) dengan animasi `Pop` / `Bounce`, koreksi per kata, terjemahan subtitle AI (`ID`, `EN`, `MS`, `JA`, `KO`), serta unduh file **`.srt`** dan **`.ass`** terpisah.
- **Hardware Encoding & Audio Studio:** Akselerasi GPU otomatis (`NVENC`, `QSV`, `AMF`, `VideoToolbox`) dengan fallback aman ke CPU (`libx264`), normalisasi audio `-14 LUFS`, serta musik latar (**BGM**) dengan *auto-ducking* (`sidechaincompress`).
- **Penyimpanan Kredensial Aman:** API key disimpan di **Windows Credential Manager / macOS Keychain** (`keyring`), bukan di database atau file teks.

---

## Teknologi

| Layer | Teknologi |
| :--- | :--- |
| **Desktop Shell** | Tauri v2 (Rust + WebView2 bawaan OS) |
| **Frontend UI** | Vanilla HTML5, CSS3 (Deep Teal Studio Theme), Native ES Modules (`ui/js/`) |
| **Backend API** | Python 3.11 + FastAPI + Uvicorn (`127.0.0.1` + per-session token + SSE) |
| **Database** | SQLite 3 (`WAL` mode + non-destructive schema migrations) |
| **AI & Vision** | Faster-Whisper, OpenCV YuNet ONNX, OpenAI-compatible LLM Providers |
| **Video Engine** | FFmpeg + `libass` + `yt-dlp` + Deno |

---

## Instalasi & Penggunaan Cepat

### 1. Pengguna Desktop (Installer)
1. Unduh installer sesuai sistem operasi dari halaman **[Releases](https://github.com/aryoblack/aryoclip/releases/latest)**:
   - Windows x64: `AryoClip-Setup-<versi>-win-x64.exe`
   - macOS: `AryoClip-<versi>-mac-arm64.dmg` (Apple Silicon) atau `AryoClip-<versi>-mac-x64.dmg` (Intel)
2. Buka menu **Pengaturan**:
   - Isi API key gratis (**Groq** / **Gemini** / **OpenRouter**) **atau** arahkan provider **Lokal / Custom** ke Ollama / LM Studio / 9Router.
   - Untuk transkrip tanpa internet, ubah mode **Transkrip** ke **Offline** lalu unduh model `Small` atau `Large v3 Turbo`.
3. Tempel URL video atau pilih file lokal di halaman **Buat klip**, pilih format & gaya caption, lalu klik **Buat klip**.

### 2. Menjalankan via Docker (Web Lokal)
```bash
docker compose up -d --build
```
Buka [http://127.0.0.1:8765](http://127.0.0.1:8765) di browser. Data sesi, model offline, dan klip tersimpan pada volume Docker `aryoclip-data`. Untuk memuat API key otomatis saat start, set environment variable `ARYOCLIP_GROQ_API_KEY`, `ARYOCLIP_GEMINI_API_KEY`, atau `ARYOCLIP_OPENROUTER_API_KEY`.

---

## Pengembangan & Build dari Source

Prasyarat: **Node.js 20+**, **Rust/Cargo** (`rustup`), dan **WebView2** (bawaan Windows 10/11).

```powershell
# Windows (PowerShell):
.\scripts\fetch-engine.ps1
npm install
npm run tauri:dev

# Sinkronkan backend & build installer Windows (.exe):
Copy-Item backend\*.py, backend\*.sql engine\backend\ -Force
Copy-Item backend\routers\*.py engine\backend\routers\ -Force
npm run tauri:build
```

```bash
# macOS / Linux:
./scripts/fetch-engine.sh
npm install
npm run tauri:dev
npm run tauri:build
```

Dokumentasi arsitektur dan audit lengkap tersedia di folder [`docs/`](docs/):
- [Architecture Overview](docs/ARCHITECTURE.md)
- [Feature Inventory](docs/FEATURE_INVENTORY.md)
- [Audit Report](docs/AUDIT_REPORT.md)
- [Dependency & License Audit](docs/DEPENDENCY_AUDIT.md)
- [Security Audit](docs/SECURITY_AUDIT.md)
- [Migration & Execution Plan](docs/MIGRATION_PLAN.md)

---

## Lisensi

AryoClip didistribusikan di bawah **[MIT License](LICENSE)**. Komponen pihak ketiga yang dibundel (termasuk FFmpeg di bawah GPLv3, Deno di bawah MIT, OpenCV YuNet di bawah Apache-2.0, dan Google Fonts di bawah SIL OFL-1.1) tunduk pada lisensi masing-masing sebagaimana didokumentasikan dalam **[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)**.

---

## Credits & Attribution

AryoClip is developed by Aryo Coding and is based on the open-source project Klipku by creative273.

This project contains original components and modifications made by Aryo Coding.

Original project:
https://github.com/creative273/klipku

---

## Dukung Aryo Coding

- **Subscribe YouTube:** [youtube.com/@aryocoding](https://www.youtube.com/@aryocoding?sub_confirmation=1)
- **Dukung via Saweria:** [saweria.co/aryocoding](https://saweria.co/aryocoding)
