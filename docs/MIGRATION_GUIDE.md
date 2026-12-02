# Migration Guide (Klipku -> AryoClip)

## Data & Konfigurasi Pengguna
- AryoClip mendukung fallback otomatis untuk environment variable `ARYOCLIP_*` maupun `KLIPKU_*`.
- Lokasi data lama di `%APPDATA%\Klipku` tetap dibaca sebagai fallback jika `%APPDATA%\AryoClip` belum ada.
- Skema database SQLite (`klipku.db`) mempertahankan kompatibilitas mundur agar riwayat proyek, transkrip, dan klip pengguna lama tidak hilang.

## API & Header Token
- Backend menerima baik `X-AryoClip-Token` maupun `X-Klipku-Token` pada header request.
- `window.aryoclip` dan `window.klipku` sama-sama diekspos oleh `electron/preload.js`.
