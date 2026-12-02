# Security Audit Report — Baseline Menuju AryoClip

Audit ini memeriksa permukaan serangan (*attack surface*) pada Electron shell, FastAPI backend, mode Web/Docker, pipeline pemrosesan media, penyimpanan kredensial, dan mekanisme auto-update.

---

## 1. Existing Security Controls (Already Strong)

1. **Renderer Isolation (`electron/main.js`):**
   - `contextIsolation: true` dan `nodeIntegration: false` sudah aktif.
   - Content-Security-Policy (CSP) ketat aktif di `ui/index.html` (`default-src 'self'; script-src 'self'`).
2. **Loopback-Only Backend + Per-Session Random Token:**
   - Backend Python hanya listen di `127.0.0.1` pada port acak (`electron/main.js`).
   - Token 48-hex (`crypto.randomBytes(24)`) dibuat setiap kali aplikasi dibuka dan divalidasi di middleware `check_token` (`backend/server.py`).
3. **No Shell Interpolation on Media Subprocesses (`backend/proc.py`, `backend/server_util.py`):**
   - Seluruh eksekusi `ffmpeg`, `ffprobe`, dan `deno` memakai `subprocess.Popen` / `subprocess.run` dengan array argumen (`shell=False`).
   - Filter ASS di `render.py` dijalankan dengan `cwd=work` menggunakan nama file relatif (`clip_<id>.ass`) sehingga karakter aneh pada path folder user tidak menginjeksi sintaks filtergraph FFmpeg.
4. **OS Credential Storage (`backend/keys.py`):**
   - API key disimpan di Windows Credential Manager / macOS Keychain via `keyring`, tidak pernah disimpan di `klipku.db` maupun dikembalikan oleh `GET /settings` (hanya mengembalikan boolean `keys.status()`).
5. **Verified Updates (`backend/app_update.py`, `backend/ytdlp_update.py`, `electron/main.js`):**
   - Unduhan update aplikasi dibatasi ke domain GitHub resmi (`ALLOWED_HOSTS`) dan diverifikasi terhadap `SHA256SUMS`.
   - `ytdlp_update.py` memverifikasi SHA256 terhadap PyPI JSON API dan memblokir ekstraksi file `.exe`, `.dll`, `.pyd`, serta path traversal `..`.
   - `app:installUpdate` di `electron/main.js` memvalidasi bahwa target installer berada di dalam folder `updatesDir` dengan ekstensi yang diizinkan.
6. **Non-Root Container & Host Check (`Dockerfile`, `backend/web.py`):**
   - Container berjalan sebagai user `klipku` (`uid 10001`), memakai `TrustedHostMiddleware` (`127.0.0.1`, `localhost`), `Referrer-Policy: no-referrer`, dan perbandingan token waktu-konstan (`secrets.compare_digest`).

---

## 2. Security Findings & Hardening Backlog (Target Phase 4)

| ID | Severity | Area | Temuan Aktual | Rekomendasi Perbaikan (Phase 4) |
| :--- | :---: | :--- | :--- | :--- |
| **SEC-01** | **Medium** | Electron IPC (`electron/main.js`) | `ipcMain.handle('shell:openPath', (_e, p) => shell.openPath(p))` dan `shell:showItem` menerima sembarang path dari renderer tanpa validasi. Jika terjadi bug XSS atau kompromi di renderer, `shell.openPath` dapat mengeksekusi binary/script lokal. | Validasi argumen `p` di `main.js`: izinkan hanya direktori output yang sah atau file hasil video (`.mp4`, `.srt`, `.ass`, `.vtt`) untuk `showItemInFolder`, dan tolak ekstensi executable (`.exe`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.msi`, `.app`). |
| **SEC-02** | **Medium** | Electron Navigation (`electron/main.js`) | `BrowserWindow` belum memasang guard `will-navigate` dan `setWindowOpenHandler`. Jika ada link eksternal tanpa handler JS yang terklik, jendela utama Electron bisa berpindah origin dari `file://` ke situs eksternal. | Tambahkan `win.webContents.on('will-navigate', ...)` (`event.preventDefault()`) dan `win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))`. |
| **SEC-03** | **Medium** | FastAPI Token Comparison & Web Mode (`backend/server.py`, `backend/web.py`) | Di `server.py:check_token`, perbandingan token memakai `got != TOKEN` (bukan `secrets.compare_digest`). Selain itu, di mode Web (`web.py`), `GET /web-info` mengembalikan token langsung tanpa autentikasi ke siapa pun yang bisa mengakses `127.0.0.1:8765` (termasuk proses lokal lain di mesin yang sama). | Gunakan `secrets.compare_digest` di `server.py`. Di mode Web/Docker, dukung opsional `ARYOCLIP_WEB_PASSWORD` / Basic atau Bearer session cookie bila pengguna mengekspos container di luar workstation tunggal, serta blokir akses lintas-origin (`Sec-Fetch-Site` check pada `/web-info`). |
| **SEC-04** | **Medium** | Custom LLM URL SSRF / Protocol Check (`backend/server.py`) | Pengaturan `custom_base_url` mengizinkan URL `http://` atau `https://` apa pun (memang dibutuhkan untuk `127.0.0.1:11434` Ollama). Namun pada mode Docker/Web bersama, input URL bebas berpotensi disalahgunakan untuk memindai layanan internal host/jaringan container. | Validasi struktur URL (`urllib.parse.urlparse`), batasi skema ke `http`/`https`, tolak kredensial inline (`user:pass@host`), tetapkan batas timeout ketat, dan pada mode Web tambahkan opsi allowlist host bila diperlukan. |
| **SEC-05** | **Low** | Local Path Input di API Desktop (`backend/server.py`) | Endpoint `POST /sessions`, `PUT /settings/watermark-image`, dan `PUT /settings/bgm-audio` menerima `file_path` / `path` lokal dari payload JSON. Di mode Web (`KLIPKU_WEB=1`), user sebenarnya memakai `/api/web-upload`, tetapi endpoint JSON `file_path` di `server.py` masih terbuka sehingga user web bisa menunjuk file di dalam filesystem container (mis. `/data/klipku.db`). | Saat `WEB == True`, tolak `file_path` langsung dari request eksternal pada `POST /sessions`, `POST /sessions/batch`, `PUT /settings/watermark-image`, dan `PUT /settings/bgm-audio` kecuali berasal dari direktori `UPLOADS` internal `web.py`. |
| **SEC-06** | **Low** | Exception Detail & Stack Trace (`backend/server.py`, `backend/pipeline.py`) | `check_token` mengembalikan `str(exc)` mentah pada HTTP 500, dan `pipeline.log` menyimpan 1.500 karakter terakhir traceback. Jika library HTTP membocorkan header/URL di pesan exception, informasi sensitif bisa ikut tercatat. | Tambahkan fungsi *secret redaction* (`redact_secrets(text)`) sebelum menulis log/error ke DB, SSE, atau HTTP response, serta berikan pesan HTTP 500 generik yang aman ke klien. |
| **SEC-07** | **Low** | Request Payload Size & Font Filename (`backend/server.py`) | FastAPI tidak membatasi ukuran body JSON secara global (selain `cookies.txt` 5 MB dan `web-upload` 4 GB/20 MB). | Tambahkan middleware pembatas ukuran request JSON (mis. maks 2 MB untuk endpoint API non-upload) dan pastikan `GET /fonts/{name}` hanya mengizinkan whitelist `styles.FONT_FILES.values()`. |
| **SEC-08** | **Low** | Docker Dependency Pinning & Healthcheck (`Dockerfile`, `compose.yaml`) | `Dockerfile` menginstal `yt-dlp` dan `yt-dlp-ejs` tanpa batas versi dan belum memiliki instruksi `HEALTHCHECK`. | Tambahkan `HEALTHCHECK` di `Dockerfile` / `compose.yaml` dan sediakan `.env.example` yang bersih tanpa kredensial. |
| **SEC-09** | **Info** | Dev Dependency `node-tar` (`package-lock.json`) | `npm audit` melaporkan 1 celah *high* pada `tar <=8.0.1` (sub-dependensi `electron-builder` saat build). | Jalankan `npm audit fix` (non-breaking) pada Phase 4. |

---

## 3. Security Documentation Deliverables (Phase 4 & Phase 7)

Pada Phase 4, proyek akan dilengkapi dengan:
- `SECURITY.md` (kebijakan pengungkapan kerentanan yang bertanggung jawab / *Responsible Disclosure*, ruang lingkup keamanan desktop vs web, dan praktik terbaik penyimpanan API key).
- `.env.example` untuk deployment Docker tanpa kredensial nyata.
- Unit test keamanan khusus (uji blokir path traversal di mode Web, uji `compare_digest`, uji redaksi API key pada log error, dan uji validasi IPC/path).
