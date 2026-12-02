"""Modular AI Provider abstraction layer (AIProviderInterface) untuk AryoClip.

Menstandarkan konfigurasi, manajemen API key, daftar model, uji koneksi,
timeout, dan pemanggilan chat completion lintas provider (Groq, Gemini, OpenRouter,
OpenAI, dan Local/Custom OpenAI-compatible endpoint).
"""
from abc import ABC, abstractmethod
from dataclasses import dataclass
import time
from typing import Any

import httpx

from config import PROVIDERS
from logging_util import redact_secrets


class AuthError(RuntimeError):
    """Key ditolak: tidak ada gunanya mencoba bagian transkrip berikutnya."""


@dataclass(frozen=True)
class ProviderSpec:
    id: str
    label: str
    base_url: str
    default_models: tuple[str, ...]
    key_url: str
    key_optional: bool = False
    window_words: int = 2400
    timeout_s: float = 180.0


class AIProviderInterface(ABC):
    """Kontrak dasar seluruh provider LLM di AryoClip."""

    def __init__(self, spec: ProviderSpec):
        self.spec = spec

    def base_url(self) -> str:
        return self.spec.base_url.rstrip("/")

    def build_headers(self, key: str | None) -> dict[str, str]:
        headers: dict[str, str] = {}
        if key:
            headers["Authorization"] = f"Bearer {key}"
        return headers

    def require_key(self, key: str | None) -> None:
        if not key and not self.spec.key_optional:
            raise RuntimeError(f"API key {self.spec.label} belum diisi. Buka Pengaturan.")

    @abstractmethod
    def chat(self, model: str, key: str | None, system: str, user: str, job: Any, json_mode: bool = True) -> str:
        """Kirim permintaan chat completion dan kembalikan teks balasan."""

    def list_models(self, key: str | None, base_url_override: str | None = None) -> tuple[bool, list[str], str]:
        """Ambil daftar model dari endpoint /models provider."""
        if not key and not self.spec.key_optional:
            return False, list(self.spec.default_models), "Key belum diisi"
        base = (base_url_override or "").strip().rstrip("/") or self.base_url()
        try:
            r = httpx.get(base + "/models", headers=self.build_headers(key), timeout=15)
        except httpx.HTTPError as e:
            return False, list(self.spec.default_models), f"Tidak bisa terhubung: {redact_secrets(str(e))}"
        if r.status_code != 200:
            return False, list(self.spec.default_models), f"Ditolak (HTTP {r.status_code})"
        try:
            payload = r.json()
            items = payload.get("data") if isinstance(payload, dict) else []
        except Exception:  # noqa: BLE001
            items = []
        return True, items or [], "OK"

    def test_connection(self, key: str | None) -> dict[str, Any]:
        if not key and not self.spec.key_optional:
            return {"ok": False, "message": "Key belum diisi"}
        try:
            r = httpx.get(self.base_url() + "/models", headers=self.build_headers(key), timeout=15)
        except httpx.HTTPError as e:
            return {"ok": False, "message": f"Tidak bisa terhubung: {redact_secrets(str(e))}"}
        if r.status_code == 200:
            return {"ok": True, "message": "Terhubung" if self.spec.key_optional and not key else "Key valid"}
        return {"ok": False, "message": f"Ditolak (HTTP {r.status_code})"}


def _err_message(r: httpx.Response) -> str:
    try:
        return redact_secrets(str(r.json()["error"]["message"]))
    except Exception:  # noqa: BLE001
        return redact_secrets(r.text[:200])


class OpenAICompatProvider(AIProviderInterface):
    """Implementasi standar untuk endpoint kompatibel OpenAI Chat Completions."""

    def chat(self, model: str, key: str | None, system: str, user: str, job: Any, json_mode: bool = True) -> str:
        self.require_key(key)
        base = self.base_url()
        body: dict[str, Any] = {
            "model": model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "temperature": 0.4,
        }
        if json_mode:
            body["response_format"] = {"type": "json_object"}
        if self.spec.id == "groq" and model.startswith("openai/gpt-oss"):
            body["reasoning_effort"] = "low"
        headers = self.build_headers(key)
        empty_retry = True
        for attempt in range(5):
            job.check()
            r = httpx.post(
                base + "/chat/completions",
                json=body,
                headers=headers,
                timeout=httpx.Timeout(self.spec.timeout_s, connect=20),
            )
            if r.status_code == 429 and attempt < 4:
                wait = float(r.headers.get("retry-after", "15") or 15)
                time.sleep(min(max(wait, 2), 65))
                continue
            if r.status_code in (401, 403):
                raise AuthError(f"API key {self.spec.label} ditolak. Cek di Pengaturan.")
            if r.status_code == 400 and json_mode and any(
                k in r.text for k in ("json_validate_failed", "response_format", "failed_generation")
            ):
                return self.chat(model, key, system, user, job, json_mode=False)
            if r.status_code >= 500 and attempt < 2:
                time.sleep(3)
                continue
            if r.status_code >= 400:
                raise RuntimeError(f"{self.spec.label} menolak permintaan (HTTP {r.status_code}): {_err_message(r)}")
            content = (r.json()["choices"][0]["message"].get("content") or "").strip()
            if not content and empty_retry:
                empty_retry = False
                continue
            return content
        raise RuntimeError(f"{self.spec.label} kena limit terus (HTTP 429). Coba model lain atau tunggu sebentar.")


class OpenRouterProvider(OpenAICompatProvider):
    def build_headers(self, key: str | None) -> dict[str, str]:
        h = super().build_headers(key)
        h["X-Title"] = "AryoClip"
        return h


class CustomLocalProvider(OpenAICompatProvider):
    def base_url(self) -> str:
        import db
        custom = (db.get_settings().get("custom_base_url") or "").strip().rstrip("/")
        return custom or super().base_url()


_WINDOW_WORDS = {"gemini": 18000, "groq": 1800, "openrouter": 2400, "openai": 5500, "custom": 2400}


def get_provider(provider_id: str) -> AIProviderInterface:
    if provider_id not in PROVIDERS:
        raise ValueError(f"Provider tidak dikenal: {provider_id}")
    cfg = PROVIDERS[provider_id]
    spec = ProviderSpec(
        id=provider_id,
        label=cfg["label"],
        base_url=cfg["base"],
        default_models=tuple(cfg["models"]),
        key_url=cfg["key_url"],
        key_optional=bool(cfg.get("key_optional")),
        window_words=_WINDOW_WORDS.get(provider_id, 2400),
    )
    if provider_id == "openrouter":
        return OpenRouterProvider(spec)
    if provider_id == "custom":
        return CustomLocalProvider(spec)
    return OpenAICompatProvider(spec)
