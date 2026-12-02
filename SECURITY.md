# Security Policy — AryoClip

## Supported Versions

Only the latest release on the `main` branch receives security updates and hot-patches.

## Security Architecture

AryoClip is designed as a **local-first** application:
- **Desktop Mode (Electron):** `contextIsolation: true`, `nodeIntegration: false`, strict CSP (`script-src 'self'`), navigation blocked outside `file://`, and renderer permissions denied by default.
- **Local API Backend (FastAPI):** Binds strictly to `127.0.0.1` on an ephemeral port with a per-session random token compared in constant time (`secrets.compare_digest`).
- **Credentials:** API keys are stored in the OS Credential Manager (Windows) or Keychain (macOS) via `keyring`, never in SQLite or plaintext files, and are redacted from logs (`logging_util.redact_secrets`).
- **Web / Docker Mode:** Runs as a non-root user (`aryoclip`), enforces `TrustedHostMiddleware`, isolates local filesystem paths to the container `uploads` directory, and caps upload/JSON sizes.
- **Updates:** Application installers, hot-patches, and `yt-dlp` wheels are downloaded only from official GitHub/PyPI hosts and verified with SHA256 checksums before execution.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.
Instead, report security concerns privately to **Aryo Coding** via GitHub Private Vulnerability Reporting (Security Advisories) on `https://github.com/aryoblack/klipku/security/advisories/new`.

Please include:
1. Description of the vulnerability and affected component (`electron/`, `backend/`, `ui/`, or `Dockerfile`).
2. Steps to reproduce or proof of concept.
3. Potential impact and suggested remediation if available.
