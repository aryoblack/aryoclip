# Database Schema

AryoClip menggunakan **SQLite** dengan `PRAGMA journal_mode = WAL` dan `PRAGMA foreign_keys = ON`.
Lokasi default di Windows: `%APPDATA%\AryoClip\klipku.db` (dengan fallback baca dari `%APPDATA%\Klipku` jika sudah ada).

## Main Tables
- `sessions`: Proyek video (`id`, `source_type`, `source_url`, `source_path`, `title`, `duration_s`, `provider`, `model`, `stage`, `opts`, `heatmap`, `created_at`, `updated_at`).
- `transcripts`: Transkrip per kata (`words` JSON) dan segmen (`segments` JSON).
- `caption_styles`: Preset dan gaya caption kustom (`font_family`, `font_size`, `animation`, `position_y`, dll).
- `clips`: Klip hasil deteksi AI atau edit manual (`start_s`, `end_s`, `score_total`, `hook_title`, `social_caption`, `segments`, `format`, `resolution`).
- `crop_tracks`: Cache analisis tracking wajah/shot.
- `export_revisions` & `export_jobs`: Snapshot dan antrian ekspor multi-varian.
- `settings`: Konfigurasi aplikasi lokal.
