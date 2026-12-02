# Third-Party Notices — AryoClip

AryoClip incorporates, bundles, or interacts with open-source software, AI models, and font assets created by third parties. All third-party components remain the property of their respective copyright holders and are governed by their original licenses.

---

## 1. Upstream Project Attribution

- **Klipku** — Original project by **creative273** (`https://github.com/creative273/klipku`)
  - License: MIT License
  - AryoClip is a fork developed and maintained by **Aryo Coding**, retaining core architecture and features from Klipku with new capabilities, security hardening, and UI/UX enhancements.

---

## 2. Bundled External Executables & Runtime (`engine/`)

### 2.1 FFmpeg & FFprobe (`GPLv3`)
- **Project:** FFmpeg (`https://ffmpeg.org`)
- **Windows Build:** `GyanD/codexffmpeg` (`https://github.com/GyanD/codexffmpeg`, `ffmpeg-7.1-essentials_build`)
- **macOS Build:** `eugeneware/ffmpeg-static` (`https://github.com/eugeneware/ffmpeg-static`)
- **License:** GNU General Public License v3.0 (`GPL-3.0-or-later`)
- **Compliance Notice:** AryoClip invokes `ffmpeg` and `ffprobe` strictly as separate command-line processes (`subprocess`) without static or dynamic linking into AryoClip's own source code. When AryoClip is distributed as a packaged installer containing FFmpeg binaries, the FFmpeg binaries are distributed under the terms of the GNU General Public License v3.0 (`https://www.gnu.org/licenses/gpl-3.0.html`). Corresponding FFmpeg source code and build configurations are available at `https://github.com/FFmpeg/FFmpeg` (tag `n7.1` / `n6.1.1`) and `https://github.com/GyanD/codexffmpeg`.

### 2.2 Python Runtime (`PSF-2.0`)
- **Project:** CPython (`https://www.python.org`) & `astral-sh/python-build-standalone` (`https://github.com/astral-sh/python-build-standalone`)
- **License:** Python Software Foundation License Version 2 (`PSF-2.0`) / BSD-3-Clause (build scripts)

### 2.3 Deno Runtime (`MIT`)
- **Project:** Deno (`https://deno.com`, `https://github.com/denoland/deno`)
- **License:** MIT License — Copyright (c) 2018-2026 the Deno authors

---

## 3. Bundled AI Models & Font Assets

### 3.1 OpenCV YuNet Face Detection Model (`Apache-2.0`)
- **Asset:** `face_detection_yunet_2023mar.onnx`
- **Source:** OpenCV Zoo (`https://github.com/opencv/opencv_zoo`)
- **License:** Apache License 2.0

### 3.2 Optional Faster-Whisper Models (Downloaded on Demand by User)
- **Assets:** `Systran/faster-whisper-small`, `mobiuslabsgmbh/faster-whisper-large-v3-turbo`
- **Source:** Hugging Face (`https://huggingface.co`) / OpenAI Whisper
- **License:** MIT License

### 3.3 Google Fonts (`SIL Open Font License 1.1`)
- **Poppins** (`Poppins-SemiBold.ttf`, `Poppins-ExtraBold.ttf`) — Copyright 2020 The Poppins Project Authors (`OFL-1.1`)
- **Anton** (`Anton-Regular.ttf`) — Copyright 2011 The Anton Project Authors (`OFL-1.1`)
- **Bebas Neue** (`BebasNeue-Regular.ttf`) — Copyright 2018 The Bebas Neue Project Authors (`OFL-1.1`)
- **Archivo Black** (`ArchivoBlack-Regular.ttf`) — Copyright 2017 The Archivo Black Project Authors (`OFL-1.1`)
- Full license text is included in `ui/fonts/OFL-Poppins.txt` and `engine/fonts/OFL-*.txt` (`http://scripts.sil.org/OFL`).

---

## 4. Desktop Shell & Build Dependencies (`package.json`)

- **Electron** (`https://github.com/electron/electron`) — MIT License (includes Chromium & Node.js components; full notices shipped in `LICENSE` and `LICENSES.chromium.html` in packaged builds).
- **electron-builder** (`https://github.com/electron-userland/electron-builder`) — MIT License (build-time only).

---

## 5. Python Libraries (`backend/requirements.txt` & Transitive Wheels)

| Package | License | Upstream |
| :--- | :--- | :--- |
| `fastapi` | MIT | `https://github.com/fastapi/fastapi` |
| `starlette` | BSD-3-Clause | `https://github.com/encode/starlette` |
| `uvicorn` | BSD-3-Clause | `https://github.com/encode/uvicorn` |
| `pydantic`, `pydantic_core`, `annotated-types` | MIT | `https://github.com/pydantic/pydantic` |
| `httpx`, `httpcore` | BSD-3-Clause | `https://github.com/encode/httpx` |
| `yt-dlp` | Unlicense | `https://github.com/yt-dlp/yt-dlp` |
| `opencv-python-headless` | Apache-2.0 | `https://github.com/opencv/opencv-python` |
| `numpy` | BSD-3-Clause | `https://github.com/numpy/numpy` |
| `keyring`, `jaraco.*` | MIT | `https://github.com/jaraco/keyring` |
| `faster-whisper` | MIT | `https://github.com/SYSTRAN/faster-whisper` |
| `ctranslate2` | MIT | `https://github.com/OpenNMT/CTranslate2` |
| `onnxruntime` | MIT | `https://github.com/microsoft/onnxruntime` |
| `huggingface_hub`, `tokenizers` | Apache-2.0 | `https://github.com/huggingface` |
| `av` (PyAV) | BSD-3-Clause | `https://github.com/PyAV-Org/PyAV` |
| `certifi` | MPL-2.0 | `https://github.com/certifi/python-certifi` |
| `tqdm` | MPL-2.0 AND MIT | `https://github.com/tqdm/tqdm` |
