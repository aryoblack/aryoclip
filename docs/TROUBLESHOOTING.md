# Troubleshooting Guide

## Mesin app gagal start / tidak merespons
- Pastikan folder `engine/` sudah terisi (`scripts/fetch-engine.ps1` atau `scripts/fetch-engine.sh`).
- Jika baru mengedit `backend/`, pastikan file sudah disalin ke `engine/backend/`.
- Buka **Pengaturan > Tes mesin** untuk menjalankan `/selftest`.

## Error API Key / HTTP 401 / 429
- Periksa kembali API key pada **Pengaturan**.
- Untuk `custom` (Ollama / 9Router), pastikan `custom_base_url` menggunakan skema `http://` atau `https://` yang valid dan service lokal sedang berjalan.

## Render lambat atau gagal
- Periksa ketersediaan GPU encoder (`nvenc`, `qsv`, `amf`) atau biarkan fallback ke `libx264` CPU.
- Pastikan FFmpeg tersedia di `engine/` atau `PATH`.
