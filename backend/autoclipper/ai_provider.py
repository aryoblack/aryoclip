"""AI Provider Abstraction, Rate Limiting, Retry, OpenAI Whisper API & Token/Cost Monitoring."""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import threading
import time
from typing import Any

import httpx

import ai_providers
from config import PROVIDERS
import db
import keys
from logging_util import get_logger, redact_secrets

log = get_logger("aryoclip.autoclipper.ai")

# Estimasi tarif per 1 juta token (USD): (input_per_1m, output_per_1m)
_TOKEN_RATES_USD: dict[str, tuple[float, float]] = {
    "gpt-4o-mini": (0.15, 0.60),
    "gpt-4o": (2.50, 10.00),
    "gpt-4.1-mini": (0.40, 1.60),
    "gemini-2.5-flash": (0.15, 0.60),
    "gemini-2.5-flash-lite": (0.075, 0.30),
    "gemini-2.5-pro": (1.25, 5.00),
    "gemini-2.0-flash": (0.10, 0.40),
    "llama-3.3-70b-versatile": (0.59, 0.79),
    "openai/gpt-oss-120b": (0.15, 0.60),
    "openai/gpt-oss-20b": (0.10, 0.30),
}

_MIN_INTERVAL_S: dict[str, float] = {
    "groq": 0.4,
    "gemini": 0.25,
    "openrouter": 0.5,
    "openai": 0.2,
    "custom": 0.05,
}


@dataclass(frozen=True)
class AIProviderResult:
    text: str
    provider: str
    model: str
    prompt_tokens: int
    completion_tokens: int
    total_tokens: int
    estimated_cost_usd: float


def _approx_tokens(text: str) -> int:
    words = len((text or "").split())
    return max(1, int(round(words * 1.35))) if words else 0


def estimate_cost_usd(provider_id: str, model: str, prompt_tokens: int, completion_tokens: int) -> float:
    if provider_id == "custom" or "free" in (model or "").lower():
        return 0.0
    in_rate, out_rate = _TOKEN_RATES_USD.get(model, (0.20, 0.80))
    cost = (prompt_tokens / 1_000_000.0) * in_rate + (completion_tokens / 1_000_000.0) * out_rate
    return round(cost, 6)


def estimate_whisper_cost_usd(duration_s: float) -> float:
    mins = max(0.0, float(duration_s)) / 60.0
    return round(mins * 0.006, 6)


def log_ai_usage(
    provider: str,
    model: str,
    operation: str,
    prompt_tokens: int,
    completion_tokens: int,
    estimated_cost_usd: float,
    session_id: str | None = None,
) -> str:
    uid = db.new_id()
    total = max(0, int(prompt_tokens) + int(completion_tokens))
    db.exec_(
        """INSERT INTO ai_usage_logs
           (id, provider, model, operation, prompt_tokens, completion_tokens, total_tokens,
            estimated_cost_usd, session_id, created_at)
           VALUES (?,?,?,?,?,?,?,?,?,?)""",
        (
            uid,
            provider,
            model,
            operation,
            max(0, int(prompt_tokens)),
            max(0, int(completion_tokens)),
            total,
            float(estimated_cost_usd),
            session_id,
            db.now(),
        ),
    )
    return uid


class ProviderRateLimiter:
    """Rate limiter thread-safe sederhana per provider."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._last_call: dict[str, float] = {}

    def wait(self, provider_id: str) -> None:
        min_gap = _MIN_INTERVAL_S.get(provider_id, 0.25)
        with self._lock:
            now_ = time.monotonic()
            prev = self._last_call.get(provider_id, 0.0)
            wait_s = min_gap - (now_ - prev)
            if wait_s > 0:
                time.sleep(wait_s)
            self._last_call[provider_id] = time.monotonic()


_limiter = ProviderRateLimiter()


class AutoClipperAIProvider:
    """Layer abstraksi AI dengan rate limiting, retry, timeout, Whisper API, dan pelacakan biaya."""

    def __init__(self, limiter: ProviderRateLimiter | None = None) -> None:
        self.limiter = limiter or _limiter

    def chat(
        self,
        system: str,
        user: str,
        operation: str = "chat",
        provider_id: str | None = None,
        model: str | None = None,
        session_id: str | None = None,
        json_mode: bool = True,
        max_retries: int = 2,
        backoff_base_s: float = 0.5,
    ) -> AIProviderResult:
        st = db.get_settings()
        pid = (provider_id or st.get("provider") or "groq").strip()
        mdl = (model or st.get("model") or PROVIDERS.get(pid, {}).get("models", ["gpt-4o-mini"])[0]).strip()
        key = keys.get(pid)
        prov = ai_providers.get_provider(pid)

        from proc import Job  # noqa: PLC0415

        last_err: Exception | None = None
        for attempt in range(max(1, int(max_retries) + 1)):
            self.limiter.wait(pid)
            try:
                raw = prov.chat(mdl, key, system, user, Job(), json_mode=json_mode)
                pt = _approx_tokens(system) + _approx_tokens(user)
                ct = _approx_tokens(raw)
                cost = estimate_cost_usd(pid, mdl, pt, ct)
                log_ai_usage(pid, mdl, operation, pt, ct, cost, session_id=session_id)
                return AIProviderResult(
                    text=raw,
                    provider=pid,
                    model=mdl,
                    prompt_tokens=pt,
                    completion_tokens=ct,
                    total_tokens=pt + ct,
                    estimated_cost_usd=cost,
                )
            except ai_providers.AuthError:
                raise
            except Exception as exc:  # noqa: BLE001
                last_err = exc
                err_txt = str(exc)
                # Jangan retry error permanen client (HTTP 400 / 404 model tidak ditemukan)
                if "HTTP 400" in err_txt or "HTTP 404" in err_txt:
                    break
                if attempt < max_retries:
                    time.sleep(backoff_base_s * (2**attempt))

        raise RuntimeError(f"AI provider {pid} gagal setelah {max_retries + 1} percobaan: {redact_secrets(str(last_err))}")

    def transcribe_whisper_api(
        self,
        audio_path: Path,
        language: str | None = None,
        session_id: str | None = None,
        timeout_s: float = 180.0,
    ) -> dict[str, Any]:
        """Transkripsi audio menggunakan OpenAI Whisper API (whisper-1) dengan word timestamps."""
        src = Path(audio_path)
        if not src.is_file():
            raise FileNotFoundError(f"File audio tidak ditemukan: {src}")
        key = (keys.get("openai") or "").strip()
        if not key:
            raise ai_providers.AuthError("API key OpenAI belum diisi untuk Whisper API.")

        self.limiter.wait("openai")
        data: list[tuple[str, str]] = [
            ("model", "whisper-1"),
            ("response_format", "verbose_json"),
            ("timestamp_granularities[]", "word"),
            ("timestamp_granularities[]", "segment"),
        ]
        if language and language != "auto":
            data.append(("language", language))

        mime = "audio/wav" if src.suffix.lower() == ".wav" else "audio/mpeg"
        with src.open("rb") as fh:
            with httpx.Client(timeout=timeout_s) as client:
                r = client.post(
                    "https://api.openai.com/v1/audio/transcriptions",
                    headers={"Authorization": f"Bearer {key}"},
                    data=data,
                    files={"file": (src.name, fh, mime)},
                )
        if r.status_code in (401, 403):
            raise ai_providers.AuthError("API key OpenAI ditolak oleh Whisper API.")
        if r.status_code != 200:
            raise RuntimeError(f"OpenAI Whisper API gagal (HTTP {r.status_code}): {redact_secrets(r.text[:200])}")

        payload = r.json() or {}
        words = [
            {
                "t": str(w.get("word") or "").strip(),
                "s": round(float(w.get("start") or 0.0), 3),
                "e": round(float(w.get("end") or 0.0), 3),
                "p": 1.0,
            }
            for w in (payload.get("words") or [])
            if str(w.get("word") or "").strip()
        ]
        segments = [
            {
                "s": round(float(s.get("start") or 0.0), 3),
                "e": round(float(s.get("end") or 0.0), 3),
                "text": str(s.get("text") or "").strip(),
            }
            for s in (payload.get("segments") or [])
            if str(s.get("text") or "").strip()
        ]
        dur = float(payload.get("duration") or (words[-1]["e"] if words else 0.0))
        cost = estimate_whisper_cost_usd(dur)
        log_ai_usage("openai", "whisper-1", "whisper_transcribe", 0, len(words), cost, session_id=session_id)
        return {"engine": "openai:whisper-1", "duration_s": dur, "words": words, "segments": segments}


def get_usage_summary(limit: int = 50) -> dict[str, Any]:
    totals = db.one(
        """SELECT COUNT(*) AS calls,
                  COALESCE(SUM(prompt_tokens), 0) AS prompt_tokens,
                  COALESCE(SUM(completion_tokens), 0) AS completion_tokens,
                  COALESCE(SUM(total_tokens), 0) AS total_tokens,
                  COALESCE(SUM(estimated_cost_usd), 0.0) AS estimated_cost_usd
           FROM ai_usage_logs"""
    ) or {}
    by_provider = db.all_(
        """SELECT provider, model, COUNT(*) AS calls,
                  COALESCE(SUM(total_tokens), 0) AS total_tokens,
                  COALESCE(SUM(estimated_cost_usd), 0.0) AS estimated_cost_usd
           FROM ai_usage_logs
           GROUP BY provider, model
           ORDER BY estimated_cost_usd DESC, total_tokens DESC"""
    )
    recent = db.all_(
        "SELECT * FROM ai_usage_logs ORDER BY created_at DESC LIMIT ?",
        (max(1, min(200, int(limit))),),
    )
    return {"totals": totals, "by_provider": by_provider, "recent": recent}
