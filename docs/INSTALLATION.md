# Installation Guide

## Desktop (Windows)
1. Unduh installer `.exe` terbaru dari halaman [Releases AryoClip](https://github.com/aryoblack/aryoclip/releases/latest).
2. Jalankan installer (aplikasi memakai **WebView2** bawaan Windows 10/11 — tidak perlu instal Chromium tambahan).
3. Buka **AryoClip**, lalu masuk ke menu **Pengaturan** untuk mengisi API key provider AI pilihan (Groq, Gemini, OpenAI, OpenRouter) atau mengaktifkan mode lokal/custom LLM.

## From Source (Developer / Build Sendiri)

### Prasyarat
- **Node.js 20+**
- **Rust & Cargo** (`https://rustup.rs`) + MSVC Build Tools (Windows)
- **WebView2 Runtime** (sudah terpasang bawaan di Windows 10/11)

### Langkah Menjalankan & Build
```powershell
git clone https://github.com/aryoblack/aryoclip.git
cd aryoclip
npm install
powershell -ExecutionPolicy Bypass -File scripts/fetch-engine.ps1

# Jalankan mode developer (Tauri WebView2)
npm run tauri:dev

# Build installer Windows (.exe)
npm run tauri:build
```
Installer hasil build tersedia di `src-tauri/target/release/bundle/nsis/`.
