# API Specification — AI Quote Video Generator

**Base Prefix:** `/api/quote-video/v1`  
Semua endpoint dilindungi autentikasi token sesi (`X-AryoClip-Token` / `?t=`).

## Niches
- `GET /niches` — Daftar semua niche (bawaan + kustom).
- `POST /niches` — Tambah niche kustom.
- `PUT /niches/{id}` — Edit niche kustom/konfigurasi niche.
- `DELETE /niches/{id}` — Hapus niche kustom (niche bawaan ditolak `400`).

## AI Generation
- `POST /generate/quote` — Hasilkan 1–5 variasi quote (`quote`, `hook`, `supporting_message`, `closing_statement`, `suggested_title`).
- `POST /generate/script` — Susun naskah narasi dari quote terpilih & durasi (`15`/`30`/`45`/`60`).
- `POST /generate/storyboard` — Hasilkan storyboard JSON terstruktur per scene dengan total durasi konsisten.

## Templates & Visual Assets
- `GET /templates` — Daftar 7 template video beserta `config_json`.
- `GET /assets` — Daftar aset di Media Library.
- `POST /assets/upload` — Upload aset lokal (`JPG`/`PNG`/`WebP`/`MP4`/`MP3`/`WAV`) dengan validasi ekstensi & metadata lisensi.
- `DELETE /assets/{id}` — Hapus aset dari library.

## Voice-over
- `GET /voices` — Daftar suara TTS tersedia (`list_voices()`).
- `POST /voices/preview` — Generate audio preview sesuai suara & speed.
- `POST /projects/{id}/audio` — Generate atau hapus audio voice-over untuk project.

## Projects & Rendering
- `POST /projects` — Buat project baru.
- `GET /projects` — Daftar semua project (My Projects).
- `GET /projects/{id}` — Detail lengkap project, variasi, scenes, dan aset terpasang.
- `PUT /projects/{id}` — Update draft/konfigurasi project (quote, script, scenes, template, visual, audio, subtitle).
- `POST /projects/{id}/duplicate` — Duplikasi project.
- `DELETE /projects/{id}` — Hapus project.
- `POST /projects/{id}/render` — Masukkan render job ke antrian asynchronous SQLite (`render_jobs`).
- `GET /render-jobs/{id}` — Status, progress (%), dan current_step render job.
- `POST /render-jobs/{id}/cancel` — Batalkan render job.
- `POST /render-jobs/{id}/retry` — Ulangi render job yang gagal/dibatalkan.
- `GET /projects/{id}/outputs` — Riwayat hasil render MP4 untuk project.
- `GET /outputs/{id}/download` — Stream/unduh file MP4 hasil render.
