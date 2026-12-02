# Docker Deployment Guide

AryoClip menyediakan mode Web lokal (`WEB=1`) melalui `backend/web.py`, `Dockerfile`, dan `compose.yaml`.

## Quick Start
```bash
docker compose up --build
```
Akses UI melalui browser di `http://localhost:8765`.

## Security Notes (WEB=1)
- Pada mode `WEB=1`, akses file lokal dibatasi ke direktori `DATA/uploads` (path di luar direktori tersebut ditolak dengan HTTP `403`).
- `Dockerfile` dilengkapi `HEALTHCHECK` ke `/web-info`.
- Lihat `.env.example` untuk daftar environment variable yang didukung.
