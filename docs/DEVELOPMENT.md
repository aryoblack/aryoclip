# Development Guide

## Project Layout
- `src-tauri/`: Shell desktop Tauri v2 (Rust `src/main.rs` + WebView2) yang menjalankan backend Python.
- `backend/`: FastAPI backend (`server.py`, `routers/`, `ai_providers.py`, `render.py`, `captions.py`, `detect.py`, `tracking.py`, `db.py`).
- `ui/`: Frontend SPA berbasis Native ES Modules (`ui/js/*.js`), `index.html`, dan `style.css`.
- `scripts/`: Script fetch engine dan test suite (`test_security.py`, `test_fase1..6.py`, `test_format_contract.py`, `test_timeline_player.js`).

## Engine Sync
Saat mengedit `backend/`, sinkronkan perubahan ke `engine/backend/` sebelum menjalankan test dengan `engine/python/python.exe` atau `npm run tauri:build`:
```powershell
Copy-Item backend\*.py, backend\*.sql engine\backend\ -Force
Copy-Item backend\routers engine\backend\routers -Recurse -Force
```
