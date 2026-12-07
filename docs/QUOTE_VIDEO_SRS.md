# Software Requirements Specification (SRS) — AI Quote Video Generator

## 1. Tujuan
Menyediakan modul **AI Quote Video Generator** di dalam **AryoClip** untuk menghasilkan video quote vertikal (`9:16` 1080x1920) maupun format lain (`720x1280`, `1080x1080`, `1920x1080`) siap upload ke TikTok, YouTube Shorts, dan Instagram Reels.

## 2. Kebutuhan Fungsional
1. **Niche Management:**
   - 11 niche default (*Motivasi, Bisnis, Finansial, Percintaan, Islami, Self Improvement, Gaming, Kehidupan, Edukasi, Fakta Unik, Custom*).
   - Pengguna dapat membuat, mengedit, dan menghapus niche kustom tanpa menghapus niche bawaan.
2. **AI Quote Generator:**
   - Input: niche, topik, bahasa (`id`/`en`), tone, jumlah variasi (1–5), target audiens.
   - Output: quote, hook, supporting message, closing statement, suggested title.
   - Mendukung edit manual, regenerate, serta fallback lokal bila tidak memakai AI cloud.
3. **AI Script & Storyboard Generator:**
   - Durasi didukung: `15`, `30`, `45`, `60` detik.
   - Output JSON terstruktur per scene (`scene_number`, `duration`, `hook`, `quote_text`, `narration`, `subtitle`, `suggested_visual`, `text_animation`, `transition`) dengan total durasi konsisten terhadap durasi project.
   - Validasi JSON ketat dengan retry terbatas dan pesan error informatif.
4. **Visual Asset Manager:**
   - Mendukung upload `JPG`, `PNG`, `WebP`, `MP4` dengan validasi ekstensi, path aman, metadata sumber, serta status lisensi/atribusi (`verified` / `unverified`).
   - Mendukung crop/positioning, blur, dark overlay, dan efek zoom/pan pada gambar statis.
5. **Voice-over (TTS Provider Abstraction):**
   - Mendukung suara pria/wanita, Bahasa Indonesia & Inggris, kontrol kecepatan (`speed`), volume, preview audio, regenerate audio, dan mode tanpa voice-over.
6. **Subtitle Generator:**
   - Sinkronisasi timestamp audio aktual (bila ada voice-over) atau timing scene; pengaturan font, ukuran, warna, outline, posisi, highlight keyword, background box, dan animasi (`none`, `pop`, `bounce`, `karaoke`).
7. **Video Templates:**
   - 7 template bawaan: *Cinematic, Minimalist, Dark Aesthetic, Nature, Luxury, Motivational, Emotional* dengan konfigurasi JSON terpisah dari renderer.
8. **FFmpeg Render Engine & Background Queue:**
   - Render MP4 (H.264 + AAC) asynchronous via SQLite `render_jobs` (`pending`, `processing`, `completed`, `failed`, `cancelled`), progress tracking, cancel, dan retry.
9. **Project Management:**
   - Buat, simpan draft, buka, edit, duplikasi, hapus project, riwayat render, dan unduh output MP4.

## 3. Kebutuhan Non-Fungsional & Keamanan
- Tidak ada kredensial/API key yang di-hardcode atau diekspos ke log/UI.
- Seluruh pemanggilan FFmpeg wajib menggunakan list argumen `subprocess` tervalidasi (tanpa `shell=True` atau interpolasi string bebas).
- Kompatibel penuh dengan fitur clipping existing serta berjalan pada mode Desktop (Tauri) dan Docker Web (`WEB=1`).
