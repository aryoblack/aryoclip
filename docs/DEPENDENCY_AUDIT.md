# Dependency & License Audit — AryoClip

Dokumen ini mengaudit seluruh dependensi langsung, dependensi transitif yang ikut dibundel, executable eksternal, model AI, dan aset font di dalam proyek.

---

## 1. Repository Source License Status

| Komponen | Lokasi | Lisensi Saat Ini | Status Kepatuhan & Tindakan |
| :--- | :--- | :--- | :--- |
| **Upstream Codebase (`creative273/klipku`)** | `backend/`, `electron/`, `ui/`, `scripts/` | **Tidak ada file `LICENSE` di dalam Git tree** (Master Prompt menginformasikan MIT) | **PERLU VERIFIKASI / TINDAKAN:** Buat file `LICENSE` (MIT) yang mencantumkan copyright `creative273` (untuk bagian original) dan `Aryo Coding` (untuk modifikasi AryoClip), **dengan syarat** repository upstream memang berlisensi MIT atau telah mendapat izin pemilik asli. |
| **AryoClip Modifications** | `backend/hwaccel.py`, `ui/js/*`, `docs/*`, fitur baru | **MIT License** | Lisensi MIT oleh Aryo Coding dengan tetap mempertahankan atribusi `creative273`. |

---

## 2. Node.js / Electron Dependencies (`package.json`)

Tidak ada `dependencies` runtime npm di dalam bundel `app.asar` (UI murni Vanilla JS tanpa paket pihak ketiga). Hanya ada 2 `devDependencies`:

| Paket | Versi | Lisensi | Peran | Status CVE (`npm audit`) |
| :--- | :--- | :--- | :--- | :--- |
| `electron` | `^45.5.0` | MIT (Chromium BSD/LGPL/MPL komponen internal) | Runtime aplikasi desktop | **0 CVE** pada paket `electron`. Wajib menyertakan file `LICENSE` & `LICENSES.chromium.html` bawaan Electron di installer (otomatis oleh `electron-builder`). |
| `electron-builder` | `^26.18.0` | MIT | Build-time packager (NSIS, DMG, ZIP) — **tidak ikut didistribusikan di runtime** | 7 advisory *build-time* pada sub-dependensi `tar` (1 high — dapat diperbaiki via `npm audit fix`) dan `minimatch` (6 moderate). Tidak berdampak pada aplikasi pengguna akhir. |

---

## 3. Python Dependencies (`backend/requirements.txt` & Bundled Wheels)

### 3.1 Direct Dependencies (`backend/requirements.txt`)

| Paket | Pin di `requirements.txt` | Versi Terpasang (`engine/`) | Lisensi | Kewajiban Distribusi |
| :--- | :--- | :--- | :--- | :--- |
| `fastapi` | `==0.115.6` | `0.115.6` | MIT | Sertakan notice MIT |
| `uvicorn` | `==0.34.0` | `0.34.0` | BSD-3-Clause | Sertakan notice BSD-3-Clause |
| `yt-dlp` | *(unpinned)* | `2026.11.23` | Unlicense (Public Domain) | Bebas; disarankan pin versi minimum di Docker & dokumentasikan auto-update wheel |
| `opencv-python-headless` | `==4.10.0.84` | `4.10.0.84` | Apache-2.0 | Sertakan notice Apache-2.0 |
| `numpy` | `<2.2` | `2.1.3` | BSD-3-Clause | Sertakan notice BSD-3-Clause |
| `keyring` | `==25.5.0` | `25.5.0` | MIT | Sertakan notice MIT |
| `httpx` | `==0.28.1` | `0.28.1` | BSD-3-Clause | Sertakan notice BSD-3-Clause |
| `faster-whisper` | `==1.2.1` | `1.2.1` | MIT | Sertakan notice MIT |

### 3.2 Notable Transitive Python Packages Bundled in `engine/python`

Seluruh paket transitif di `engine/python/Lib/site-packages` telah diperiksa metadata lisensinya:
- **MIT:** `annotated-types`, `anyio`, `backports.tarfile`, `ctranslate2`, `filelock`, `h11`, `jaraco.classes`, `jaraco.context`, `jaraco.functools`, `more-itertools`, `onnxruntime`, `pydantic`, `pydantic_core`, `PyYAML`, `truststore`, `typing-inspection`, `zipp`.
- **BSD-3-Clause / BSD:** `av` (PyAV — catatan: wheel binary `av` di PyPI dapat memaketkan library FFmpeg LGPL/GPL; di Klipku `faster-whisper` memakai `load_audio` via `ffmpeg.exe` eksternal ketika input berupa `np.ndarray`, namun wheel `av` tetap ikut terpasang sebagai dependensi `faster-whisper`), `click`, `colorama`, `fsspec`, `httpcore`, `idna`, `protobuf`, `pywin32-ctypes`, `starlette`.
- **Apache-2.0:** `flatbuffers`, `hf-xet`, `huggingface_hub`, `importlib_metadata`, `lazy-importer`, `tokenizers`, `packaging` (Apache-2.0 OR BSD-2-Clause).
- **MPL-2.0 (Weak Copyleft — File-level):** `certifi`, `tqdm` (MPL-2.0 AND MIT). Aman dibundel tanpa modifikasi file sumbernya; wajib dicantumkan di `THIRD-PARTY-NOTICES.md`.
- **PSF-2.0:** Python Embeddable Runtime (`3.11.9` Windows) / `python-build-standalone` (`3.11.18` macOS) & `typing_extensions`.

**Kesimpulan Paket Python:** Tidak ada paket Python murni yang memaksakan lisensi GPL pada kode Python AryoClip. Semua kompatibel dengan proyek utama berlisensi MIT selama atribusi disertakan di `THIRD-PARTY-NOTICES.md`.

---

## 4. Bundled External Binaries, Models & Fonts (`engine/`)

| Aset / Binary | Sumber Unduhan | Lisensi | Copyleft? | Kewajiban Kepatuhan pada Distribusi Binary |
| :--- | :--- | :--- | :---: | :--- |
| **`ffmpeg.exe` & `ffprobe.exe` (Windows)** | `GyanD/codexffmpeg` (`ffmpeg-7.1-essentials_build`) | **GPLv3** (`--enable-gpl --enable-version3 --enable-libx264 --enable-libass`) | **YA (GPLv3)** | Dieksekusi sebagai proses terpisah (`subprocess` CLI, tidak di-*link* ke kode Python). Namun jika didistribusikan dalam satu installer, wajib menyertakan salinan lisensi GPLv3, pemberitahuan jelas bahwa FFmpeg berlisensi GPLv3, dan tautan/penawaran tertulis kode sumber FFmpeg v7.1 yang sesuai. |
| **`ffmpeg` & `ffprobe` (macOS)** | `eugeneware/ffmpeg-static` (`b6.1.1`) | **GPLv2+ / GPLv3** | **YA (GPL)** | Kewajiban yang sama: cantumkan lisensi GPL dan sumber kode FFmpeg pada `THIRD-PARTY-NOTICES.md` & installer. |
| **`deno` (`deno.exe` / `deno`)** | `denoland/deno` | **MIT** | Tidak | Cantumkan notice MIT Deno di `THIRD-PARTY-NOTICES.md`. |
| **YuNet Face Detection Model** | `opencv/opencv_zoo` (`face_detection_yunet_2023mar.onnx`) | **Apache-2.0** | Tidak | Cantumkan notice Apache-2.0 OpenCV Zoo di `THIRD-PARTY-NOTICES.md`. |
| **Whisper Offline Models** | HuggingFace (`Systran/faster-whisper-small`, `mobiuslabsgmbh/faster-whisper-large-v3-turbo`) | **MIT** | Tidak | Tidak ikut dibundel di installer (diunduh opsional oleh pengguna saat runtime). |
| **Caption Fonts** (`Poppins`, `Anton`, `Bebas Neue`, `Archivo Black`) | `google/fonts` (`ofl/*`) | **SIL Open Font License 1.1 (OFL-1.1)** | Tidak (Font license) | Wajib menyertakan teks `OFL.txt` untuk **kelima** keluarga font (saat ini `fetch-engine.ps1` baru mengunduh `OFL-Poppins.txt` — perlu dilengkapi untuk `Anton`, `Bebas Neue`, dan `Archivo Black` pada Phase 2/7). |

---

## 5. Actionable Compliance Checklist for Phase 2 & Phase 7

1. **Verifikasi Lisensi Upstream `creative273/klipku`:** Pastikan status MIT pada repo asal terdokumentasi jelas.
2. **Buat `LICENSE` (MIT):** Pertahankan copyright original `creative273` + tambahkan copyright `Aryo Coding` untuk kontribusi baru.
3. **Buat `THIRD-PARTY-NOTICES.md`:** Cantumkan seluruh atribusi MIT, BSD, Apache-2.0, MPL-2.0, PSF-2.0, SIL OFL-1.1, serta pemberitahuan & tautan source code **GPLv3 untuk FFmpeg**.
4. **Lengkapi File Lisensi Font OFL:** Unduh/sertakan `OFL.txt` untuk `Anton`, `Bebas Neue`, dan `Archivo Black` di `engine/fonts/` (selain `OFL-Poppins.txt`).
5. **Jalankan `npm audit fix` (tanpa `--force`):** Menutup 1 celah *high* pada `node-tar` di devDependencies tanpa breaking change.
