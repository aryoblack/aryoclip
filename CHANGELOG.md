# Changelog

All notable changes to **AryoClip** are documented in this file.

## [1.4.4-aryoclip.1] - 2026-12-02

### Added
- **Rebranding & Identity**: Rebranded fork of `creative273/klipku` into **AryoClip — AI-Powered Video Clipping Studio** by **Aryo Coding** with Deep Teal (`#115E59`) visual identity.
- **License Compliance**: Added MIT `LICENSE` preserving `creative273` attribution and `THIRD-PARTY-NOTICES.md` covering FFmpeg, Whisper, YuNet, Deno, and Google Fonts (SIL OFL-1.1).
- **Modular Backend**: Added `backend/ai_providers.py` (`AIProviderInterface`), `backend/logging_util.py` (with secret redaction), and split `backend/server.py` into `backend/routers/`.
- **Security Hardening**: Added `secrets.compare_digest` token verification, JSON payload size limits (`413`), `WEB=1` path isolation (`403`), Electron navigation/permission guards, `SECURITY.md`, and `.env.example`.
- **Modern Creative Studio UI**: Added Studio Dashboard (`GET /dashboard`), Processing Queue (`GET /queue`), and responsive layout in `ui/js/dashboard.js` and `ui/js/queue.js`.
- **New Features**: Added OpenAI provider support, WebVTT (`.vtt`) export with timing offset & keyword highlighting, Social Media Presets (`GET /presets/social`), silence trimming helper with configurable padding, project rename (`PATCH /sessions/{id}`), and export history (`GET /sessions/{id}/exports`).
