"""Voice Cloning & TTS Provider Abstraction Layer.

Memisahkan secara jujur provider yang benar-benar mendukung Voice Cloning
(ElevenLabs Instant Voice Cloning, Local RVC) dari TTS standar (Edge-TTS, Windows SAPI).
"""
from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import httpx

import db
import keys
import narrator
from logging_util import redact_secrets

ELEVENLABS_API = "https://api.elevenlabs.io/v1"


@dataclass(frozen=True)
class VoiceCapabilities:
    provider_id: str
    label: str
    supports_cloning: bool
    supports_speed: bool
    supports_emotion: bool
    requires_key: bool = False


class VoiceProviderInterface(ABC):
    capabilities: VoiceCapabilities

    @abstractmethod
    def synthesize(
        self,
        text: str,
        out_dir: Path,
        *,
        language: str = "id",
        profile: dict[str, Any] | None = None,
        speed: float = 1.0,
        emotion: str = "neutral",
        voice_id: str | None = None,
    ) -> Path:
        """Sintesis teks menjadi file audio di `out_dir`."""


class ElevenLabsVoiceProvider(VoiceProviderInterface):
    capabilities = VoiceCapabilities(
        provider_id="elevenlabs",
        label="ElevenLabs (Voice Cloning)",
        supports_cloning=True,
        supports_speed=True,
        supports_emotion=True,
        requires_key=True,
    )

    def _require_key(self) -> str:
        k = (keys.get("elevenlabs") or "").strip()
        if not k:
            raise RuntimeError("API key ElevenLabs belum diisi. Buka Pengaturan untuk mengisi key ElevenLabs.")
        if not k.startswith("sk_"):
            raise RuntimeError(
                "API key ElevenLabs yang tersimpan bukan Secret Key (tidak diawali 'sk_'). "
                "Kemungkinan Anda menempelkan API Key ID. Salin Secret API Key yang diawali 'sk_' dari ElevenLabs."
            )
        return k

    def ensure_voice_id(self, profile: dict[str, Any]) -> str:
        if not profile.get("consent_confirmed"):
            raise PermissionError("Izin pemilik suara (consent) belum dikonfirmasi; sampel tidak boleh dikirim ke provider.")
        existing = str(profile.get("provider_voice_id") or "").strip()
        if existing:
            return existing

        src = Path(profile.get("sample_path") or "")
        if not src.is_file():
            raise FileNotFoundError("File sampel suara profil tidak ditemukan di disk")

        key = self._require_key()
        mime = "audio/wav" if src.suffix.lower() == ".wav" else "audio/mpeg"
        vname = f"AryoClip-{profile.get('name') or profile['id']}"[:40]
        with src.open("rb") as fh:
            with httpx.Client(timeout=60) as client:
                r = client.post(
                    f"{ELEVENLABS_API}/voices/add",
                    headers={"xi-api-key": key},
                    data={"name": vname, "description": "AryoClip Voice Studio Profile"},
                    files={"files": (src.name, fh, mime)},
                )
        if r.status_code not in (200, 201):
            msg = redact_secrets(r.text[:220])
            if "api_key_id_used_as_api_key" in msg or "invalid_api_key" in msg:
                raise RuntimeError(
                    "API key ElevenLabs tidak valid (API Key ID terdeteksi atau key salah). "
                    "Gunakan Secret API Key yang diawali 'sk_' dari ElevenLabs."
                )
            raise RuntimeError(f"ElevenLabs voice clone gagal (HTTP {r.status_code}): {msg}")

        vid = str((r.json() or {}).get("voice_id") or "").strip()
        if not vid:
            raise RuntimeError("ElevenLabs tidak mengembalikan voice_id")
        db.exec_(
            "UPDATE voice_profiles SET provider_voice_id=?, updated_at=? WHERE id=?",
            (vid, db.now(), profile["id"]),
        )
        profile["provider_voice_id"] = vid
        return vid

    def synthesize(
        self,
        text: str,
        out_dir: Path,
        *,
        language: str = "id",
        profile: dict[str, Any] | None = None,
        speed: float = 1.0,
        emotion: str = "neutral",
        voice_id: str | None = None,
    ) -> Path:
        if not profile:
            raise ValueError("Profil suara wajib dipilih untuk ElevenLabs Voice Cloning")
        key = self._require_key()
        vid = self.ensure_voice_id(profile)

        stability = 0.35 if emotion in ("enthusiastic", "hyped", "intense", "playful") else 0.55
        style_val = 0.45 if emotion in ("enthusiastic", "epic", "intense", "dramatic") else 0.15

        out_dir.mkdir(parents=True, exist_ok=True)
        out_mp3 = out_dir / f"el_{db.new_id()[:8]}.mp3"
        payload: dict[str, Any] = {
            "text": " ".join(text.split()),
            "model_id": "eleven_multilingual_v2",
            "voice_settings": {
                "stability": stability,
                "similarity_boost": 0.82,
                "style": style_val,
                "speed": max(0.75, min(1.20, float(speed))),
            },
        }
        with httpx.Client(timeout=60) as client:
            r = client.post(
                f"{ELEVENLABS_API}/text-to-speech/{vid}",
                headers={"xi-api-key": key, "Accept": "audio/mpeg", "Content-Type": "application/json"},
                json=payload,
            )
        if r.status_code != 200 or len(r.content) < 256:
            raise RuntimeError(f"ElevenLabs TTS gagal (HTTP {r.status_code}): {redact_secrets(r.text[:220])}")
        out_mp3.write_bytes(r.content)
        return out_mp3


class RVCVoiceProvider(VoiceProviderInterface):
    capabilities = VoiceCapabilities(
        provider_id="rvc",
        label="Local RVC (Voice Cloning)",
        supports_cloning=True,
        supports_speed=True,
        supports_emotion=False,
        requires_key=False,
    )

    def synthesize(
        self,
        text: str,
        out_dir: Path,
        *,
        language: str = "id",
        profile: dict[str, Any] | None = None,
        speed: float = 1.0,
        emotion: str = "neutral",
        voice_id: str | None = None,
    ) -> Path:
        if profile and not profile.get("consent_confirmed"):
            raise PermissionError("Izin pemilik suara (consent) belum dikonfirmasi.")
        from quote_video.voice_clone import get_rvc_config  # noqa: PLC0415

        cfg = get_rvc_config()
        rvc_url = cfg["rvc_server_url"]
        if not rvc_url:
            raise RuntimeError("Server RVC lokal belum dikonfigurasi. Isi URL Server RVC di Pengaturan / Quote Video.")

        base_dir = out_dir / "rvc_base"
        base_audio = EdgeTTSVoiceProvider().synthesize(
            text,
            base_dir,
            language=language,
            speed=speed,
            voice_id=cfg["rvc_base_voice"] or voice_id,
        )
        mime = "audio/wav" if base_audio.suffix.lower() == ".wav" else "audio/mpeg"
        form_data = {
            "model_path": cfg["rvc_model_path"],
            "index_path": cfg["rvc_index_path"],
            "pitch": str(cfg["rvc_pitch"]),
        }
        try:
            with base_audio.open("rb") as fh:
                with httpx.Client(timeout=180) as client:
                    r = client.post(
                        f"{rvc_url}/convert",
                        data=form_data,
                        files={"file": (base_audio.name, fh, mime)},
                    )
        except httpx.HTTPError as exc:
            raise RuntimeError(f"Tidak bisa terhubung ke server RVC ({rvc_url}): {redact_secrets(str(exc))}") from None

        if r.status_code != 200 or len(r.content) < 256:
            raise RuntimeError(f"Server RVC gagal (HTTP {r.status_code}): {redact_secrets(r.text[:220])}")

        out_dir.mkdir(parents=True, exist_ok=True)
        is_wav = r.content[:4] == b"RIFF" or "wav" in (r.headers.get("content-type") or "").lower()
        out_file = out_dir / f"rvc_{db.new_id()[:8]}.{'wav' if is_wav else 'mp3'}"
        out_file.write_bytes(r.content)
        return out_file


class EdgeTTSVoiceProvider(VoiceProviderInterface):
    capabilities = VoiceCapabilities(
        provider_id="edge-tts",
        label="Edge-TTS Neural (Standard TTS, Non-Cloning)",
        supports_cloning=False,
        supports_speed=True,
        supports_emotion=False,
        requires_key=False,
    )

    def synthesize(
        self,
        text: str,
        out_dir: Path,
        *,
        language: str = "id",
        profile: dict[str, Any] | None = None,
        speed: float = 1.0,
        emotion: str = "neutral",
        voice_id: str | None = None,
    ) -> Path:
        clean = " ".join((text or "").split())
        if not clean:
            raise ValueError("Naskah tidak boleh kosong")
        out_dir.mkdir(parents=True, exist_ok=True)
        chosen = (voice_id or (profile or {}).get("provider_voice_id") or "").strip()
        if not chosen or "Neural" not in chosen:
            chosen = "id-ID-ArdiNeural" if language == "id" else "en-US-GuyNeural"

        pct = round((max(0.75, min(1.25, float(speed))) - 1.0) * 100)
        rate_str = f"{pct:+d}%"

        try:
            import asyncio
            import edge_tts  # type: ignore  # noqa: PLC0415

            out_mp3 = out_dir / f"edge_{db.new_id()[:8]}.mp3"

            async def _run():
                comm = edge_tts.Communicate(clean, chosen, rate=rate_str)
                await comm.save(str(out_mp3))

            asyncio.run(_run())
            if out_mp3.is_file() and out_mp3.stat().st_size > 100:
                return out_mp3
        except Exception:  # noqa: BLE001
            pass

        # Fallback offline Windows SAPI jika edge-tts gagal/offline
        return WindowsSAPIVoiceProvider().synthesize(
            clean, out_dir, language=language, profile=profile, speed=speed, emotion=emotion
        )


class WindowsSAPIVoiceProvider(VoiceProviderInterface):
    capabilities = VoiceCapabilities(
        provider_id="sapi",
        label="Windows SAPI Offline (Standard TTS, Non-Cloning)",
        supports_cloning=False,
        supports_speed=True,
        supports_emotion=False,
        requires_key=False,
    )

    def synthesize(
        self,
        text: str,
        out_dir: Path,
        *,
        language: str = "id",
        profile: dict[str, Any] | None = None,
        speed: float = 1.0,
        emotion: str = "neutral",
        voice_id: str | None = None,
    ) -> Path:
        out_dir.mkdir(parents=True, exist_ok=True)
        out_wav = out_dir / f"sapi_{db.new_id()[:8]}.wav"
        v = (voice_id or "").removeprefix("sapi:")
        if not narrator._synth_windows_sapi(text, out_wav, voice_name=v or None):  # noqa: SLF001
            raise RuntimeError("Windows SAPI TTS gagal menghasilkan audio")
        return out_wav


PROVIDERS: dict[str, VoiceProviderInterface] = {
    "elevenlabs": ElevenLabsVoiceProvider(),
    "rvc": RVCVoiceProvider(),
    "edge-tts": EdgeTTSVoiceProvider(),
    "sapi": WindowsSAPIVoiceProvider(),
}


def list_provider_capabilities() -> list[dict[str, Any]]:
    from quote_video.voice_clone import is_rvc_configured  # noqa: PLC0415

    el_ok = bool((keys.get("elevenlabs") or "").strip())
    rvc_ok = is_rvc_configured()
    out = []
    for pid, prov in PROVIDERS.items():
        c = prov.capabilities
        available = True
        if pid == "elevenlabs":
            available = el_ok
        elif pid == "rvc":
            available = rvc_ok
        out.append({
            "id": c.provider_id,
            "label": c.label,
            "supports_cloning": c.supports_cloning,
            "supports_speed": c.supports_speed,
            "supports_emotion": c.supports_emotion,
            "requires_key": c.requires_key,
            "configured": available,
        })
    return out


def get_voice_provider(provider_id: str | None) -> VoiceProviderInterface:
    pid = (provider_id or "edge-tts").strip().lower()
    return PROVIDERS.get(pid) or PROVIDERS["edge-tts"]
