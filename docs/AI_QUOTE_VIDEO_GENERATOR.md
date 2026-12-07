# AryoClip — AI Quote Video Generator

Dokumentasi arsitektur dan panduan penggunaan fitur **AI Quote Video Generator** di AryoClip (Tauri v2 + Rust + SQLite + FFmpeg).

## 1. Arsitektur Modular (`src-tauri/src/quote/`)

Fitur ini terintegrasi langsung ke dalam Rust library AryoClip (`aryoclip_lib::quote`) tanpa mengubah engine existing, Tauri shell, atau tabel SQLite lama:

| Modul | Tanggung Jawab |
|---|---|
| `migrations.rs` | Migrasi SQLite aditif & idempoten (`quote_schema_migrations`) untuk 10 tabel (`quote_projects`, `quote_items`, `quote_storyboards`, `quote_scenes`, `quote_templates`, `quote_assets`, `quote_voice_profiles`, `quote_render_jobs`, `quote_render_logs`, `quote_generation_history`), upgrade aman dari schema legacy, serta seed 8 template bawaan & profil suara bawaan. |
| `ai_service.rs` (`QuoteAIService`) | Menghasilkan quote original (hook, main message, closing, caption, hashtags, suggested title, kategori emosi, saran visual & musik) menggunakan provider AI AryoClip (OS Keyring) + deduplikasi SHA-256 terhadap `quote_generation_history` + fallback kreatif multi-bahasa offline. |
| `storyboard_service.rs` (`StoryboardService`) | Memecah quote menjadi scene terstruktur berdasarkan durasi video, sinkronisasi timing terhadap durasi voice-over, animasi, posisi teks, transisi, dan cue musik. |
| `visual_service.rs` (`VisualAssetService`) | 3 sumber visual: Local Assets (dengan validasi path & ukuran), Online Stock (Pexels API via OS Keyring dengan metadata lisensi), serta AI/Procedural Studio Backdrop sebagai fallback terjamin. |
| `voice_service.rs` (`VoiceOverService`) | Sintesis TTS (OpenAI TTS jika key aktif, Windows SAPI offline, fallback WAV), kontrol speed & pitch via FFmpeg, preview audio, dan manajemen custom voice profile dengan konfirmasi izin pemilik suara (`consent_confirmed`). |
| `animation_service.rs` (`AnimationService`) | 10 template animasi (`Fade In`, `Fade Out`, `Typewriter`, `Word Reveal`, `Zoom In`, `Slide Up`, `Slide Left`, `Cinematic Reveal`, `Blur Reveal`, `Highlight Animation`), auto-wrapping, dynamic font sizing, dan smartphone safe area. |
| `subtitle_service.rs` (`SubtitleService`) | Generator subtitle ASS sinkron dengan 4 mode (`Word by word`, `Sentence by sentence`, `Highlight keyword`, `Karaoke style`), custom font/size, outline, shadow, dan posisi responsif. |
| `music_service.rs` (`MusicService`) | Import musik lokal + kategori + procedural royalty-free ambient bed + filter FFmpeg untuk volume, fade-in/out, automatic ducking (`sidechaincompress`), dan `loudnorm`. |
| `render_service.rs` (`QuoteRenderService`) | Rendering FFmpeg MP4 H.264 + AAC asynchronous (`tokio::process::Command`), preset 1080×1920 (9:16), 1920×1080 (16:9), 1080×1080 (1:1), progress real-time (`-progress pipe:1`), dan pembatalan langsung. |
| `template_service.rs` (`QuoteTemplateService`) | 8 template bawaan (`Motivational Cinematic`, `Dark Motivation`, `Luxury Quote`, `Emotional Story`, `Islamic Reminder`, `Nature Inspiration`, `Minimalist Quote`, `Business Mindset`) + CRUD & duplikasi custom template. |
| `job_manager.rs` (`QuoteJobManager` & `QuoteGeneratorService`) | Orchestrator & antrean batch async dengan batas concurrency (maks 2 render paralel), isolasi error per job, retry yang memanfaatkan intermediate assets, dan pencatatan log ke `quote_render_logs`. |

## 2. Alur Penggunaan di Aplikasi AryoClip

1. Buka menu **AI Quote Video** di sidebar kiri.
2. **Dashboard**: pantau statistik project, video selesai, antrean aktif, template, dan assets.
3. **Create Quote Video**:
   - Pilih **Niche**, **Tema**, **Bahasa**, **Durasi** (15/30/45/60s atau Custom), **Video Ratio** (9:16, 16:9, 1:1), **Visual Style**, **Voice**, **Subtitle Style** + **Animasi Teks**, **Music Style**, dan **Quantity / Batch** (1, 5, 10, atau Custom).
   - Klik **Buat Project & Generate Quote AI** untuk mengedit quote & storyboard secara interaktif, atau klik **Generate & Render Sekarang** untuk langsung memproses single/batch ke antrean.
4. **AI Quote Editor**: pilih dari 3 alternatif AI, klik **Regenerate**, atau edit manual Hook, Quote, Main Message, Closing, Caption, dan Hashtags.
5. **Storyboard Editor**: sesuaikan teks, animasi, dan posisi teks per scene lalu klik **Render Video MP4**.
6. **Template Library**: terapkan, duplikasi, buat baru, atau hapus template kustom.
7. **Voice Settings & Music/Assets**: uji preview suara, impor musik/visual lokal, atau simpan Pexels API Key di OS Keyring.
8. **Render Queue**: pantau progres real-time, **Cancel**, **Retry**, dan lihat **Log** setiap job.
9. **Generated Videos & History**: putar preview MP4 langsung di aplikasi, buka lokasi file di folder output (`Videos/AryoClip/QuoteVideos`), dan telusuri riwayat quote yang pernah dibuat.

## 3. Menjalankan Test

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --test quote_generator_tests -- --nocapture
```
