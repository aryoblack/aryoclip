# Installation Guide

## Desktop (Windows)
1. Unduh installer `.exe` atau paket portable dari halaman Release AryoClip.
2. Jalankan installer dan buka **AryoClip**.
3. Di menu **Pengaturan**, masukkan API key provider pilihan (Groq, Gemini, OpenAI, OpenRouter) atau aktifkan mode lokal/custom LLM.

## From Source
```bash
git clone https://github.com/aryoblack/klipku.git aryoclip
cd aryoclip
npm install
powershell -ExecutionPolicy Bypass -File scripts/fetch-engine.ps1
npm start
```
