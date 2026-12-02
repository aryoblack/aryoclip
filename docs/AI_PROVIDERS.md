# AI Providers Guide

AryoClip menggunakan `AIProviderInterface` di `backend/ai_providers.py` agar setiap provider kompatibel dengan deteksi momen, terjemahan, dan pembuatan caption.

## Supported Providers
- **Groq** (`groq`) — Cepat untuk LLM & Whisper online (`whisper-large-v3-turbo`).
- **Google Gemini** (`gemini`) — Jendela konteks besar (`18000` kata/chunk).
- **OpenAI** (`openai`) — `gpt-4o-mini`, `gpt-4o`, `gpt-4.1-mini`.
- **OpenRouter** (`openrouter`) — Akses multi-model melalui satu API key.
- **Custom / Local** (`custom`) — Kompatibel dengan Ollama, LM Studio, atau 9Router (OpenAI-compatible `/v1` endpoint).

## Security
- API key tidak pernah disimpan di source code atau log frontend.
- `backend/logging_util.py` menyensor token/API key (`redact_secrets`) sebelum ditulis ke log.
- `custom_base_url` divalidasi agar hanya menerima skema `http`/`https` tanpa kredensial tertanam di URL.
