# API Reference

Semua endpoint API lokal membutuhkan header `X-AryoClip-Token` (atau `X-Klipku-Token` untuk kompatibilitas) atau query `?t=` untuk media streaming.

## System & Dashboard
- `GET /health` — Status server dan versi aplikasi.
- `GET /dashboard` — Statistik proyek, klip, ekspor, dan proyek/ekspor terbaru.
- `GET /queue` — Antrian pemrosesan video dan ekspor klip.
- `GET /presets/social` — Daftar preset resolusi media sosial (TikTok, Reels, Shorts, YouTube, Custom).

## Sessions & Projects
- `POST /sessions` — Buat proyek/sesi baru dari URL atau file lokal.
- `POST /sessions/batch` — Buat antrian banyak URL sekaligus.
- `GET /sessions`, `GET /sessions/{sid}`, `DELETE /sessions/{sid}` — Daftar, detail, dan hapus proyek.
- `PATCH /sessions/{sid}` — Ubah judul proyek.
- `GET /sessions/{sid}/exports` — Riwayat ekspor pada proyek.
- `POST /sessions/{sid}/cancel`, `POST /sessions/{sid}/retry` — Batalkan atau ulangi proses.

## Clips, Subtitles & Exports
- `POST /clips/{cid}/preview` — Render preview framing.
- `GET /clips/{cid}/subtitle?fmt=srt|ass|vtt&offset_s=0.0` — Ekspor subtitle `.srt`, `.ass`, atau `.vtt`.
- `POST /clips/{cid}/translate` — Terjemahkan subtitle klip.
- `POST /clips/{cid}/social-caption` — Generate caption media sosial.
- `POST /clips/{cid}/export` — Mulai antrian ekspor multi-varian.
