"""AI Voice Cloning (ElevenLabs Instant Voice Cloning & Local Edge-TTS + RVC)."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

import httpx

import db
import keys
import narrator
from logging_util import redact_secrets

ELEVENLABS_API = "https://api.elevenlabs.io/v1"


def _validate_rvc_url(url: str) -> str:
    clean = (url or "").strip().rstrip("/")
    if not clean:
        return ""
    parsed = urlparse(clean)
    if parsed.scheme not in ("http", "https") or not parsed.netloc or parsed.username or parsed.password:
        raise ValueError("URL server RVC harus berupa http:// atau https:// yang valid tanpa kredensial")
    return clean


def get_rvc_config() -> dict[str, Any]:
    st = db.get_settings()
    return {
        "rvc_server_url": str(st.get("rvc_server_url") or "").strip().rstrip("/"),
        "rvc_model_path": str(st.get("rvc_model_path") or "").strip(),
        "rvc_index_path": str(st.get("rvc_index_path") or "").strip(),
        "rvc_pitch": int(st.get("rvc_pitch") or 0),
        "rvc_base_voice": str(st.get("rvc_base_voice") or "").strip(),
        "voice_clone_engine": str(st.get("voice_clone_engine") or "").strip(),
    }


def save_rvc_config(
    server_url: str = "",
    model_path: str = "",
    index_path: str = "",
    pitch: int = 0,
    base_voice: str = "",
) -> dict[str, Any]:
    clean_url = _validate_rvc_url(server_url)
    clean_model = (model_path or "").strip()
    clean_index = (index_path or "").strip()
    clamped_pitch = max(-12, min(12, int(pitch or 0)))
    clean_base = (base_voice or "").strip()

    db.set_setting("rvc_server_url", clean_url)
    db.set_setting("rvc_model_path", clean_model)
    db.set_setting("rvc_index_path", clean_index)
    db.set_setting("rvc_pitch", clamped_pitch)
    db.set_setting("rvc_base_voice", clean_base)
    if clean_url:
        db.set_setting("voice_clone_engine", "rvc")
    elif keys.get("elevenlabs"):
        db.set_setting("voice_clone_engine", "elevenlabs")
    else:
        db.set_setting("voice_clone_engine", "")
    return get_cloning_status()


def is_rvc_configured() -> bool:
    return bool(get_rvc_config()["rvc_server_url"])


def is_elevenlabs_configured() -> bool:
    return bool(keys.get("elevenlabs"))


def active_cloning_engine() -> str | None:
    cfg = get_rvc_config()
    pref = cfg["voice_clone_engine"]
    if pref == "rvc" and cfg["rvc_server_url"]:
        return "rvc"
    if pref == "elevenlabs" and is_elevenlabs_configured():
        return "elevenlabs"
    if cfg["rvc_server_url"]:
        return "rvc"
    if is_elevenlabs_configured():
        return "elevenlabs"
    return None


def is_cloning_configured() -> bool:
    return active_cloning_engine() is not None


def get_cloning_status() -> dict[str, Any]:
    cfg = get_rvc_config()
    return {
        "elevenlabs_configured": is_elevenlabs_configured(),
        "rvc_configured": is_rvc_configured(),
        "active_engine": active_cloning_engine(),
        **cfg,
    }


def _require_key() -> str:
    k = (keys.get("elevenlabs") or "").strip()
    if not k:
        raise RuntimeError(
            "ElevenLabs API key belum diisi. Masukkan ElevenLabs API key di Step 4 (Audio) untuk AI Voice Cloning."
        )
    if not k.startswith("sk_"):
        raise RuntimeError(
            "API key ElevenLabs yang tersimpan bukan Secret Key (tidak diawali 'sk_'). "
            "Kemungkinan Anda menempelkan API Key ID. Buat/salin ulang Secret API Key yang diawali 'sk_' di ElevenLabs."
        )
    return k


def _get_voice_asset(asset_id: str) -> dict[str, Any]:
    row = db.one("SELECT * FROM media_assets WHERE id=? AND media_type='audio'", (asset_id,))
    if not row:
        raise FileNotFoundError("Contoh suara tidak ditemukan di Media Library")
    try:
        row["metadata"] = json.loads(row.get("metadata_json") or "{}")
    except json.JSONDecodeError:
        row["metadata"] = {}
    return row


def ensure_cloned_voice_id(asset_id: str) -> str:
    """Clone contoh suara ke ElevenLabs (sekali saja per aset) dan simpan voice_id di metadata."""
    key = _require_key()
    asset = _get_voice_asset(asset_id)
    meta = dict(asset.get("metadata") or {})
    existing_vid = str(meta.get("elevenlabs_voice_id") or "").strip()
    if existing_vid:
        return existing_vid

    src = Path(asset.get("file_path") or "")
    if not src.is_file():
        raise FileNotFoundError("File contoh suara tidak ditemukan di disk")

    mime = "audio/wav" if src.suffix.lower() == ".wav" else "audio/mpeg"
    voice_name = f"AryoClip-{asset.get('name') or asset_id}"[:40]
    with src.open("rb") as fh:
        with httpx.Client(timeout=60) as client:
            r = client.post(
                f"{ELEVENLABS_API}/voices/add",
                headers={"xi-api-key": key},
                data={"name": voice_name, "description": "AryoClip AI Quote Video Voice Sample"},
                files={"files": (src.name, fh, mime)},
            )
    if r.status_code not in (200, 201):
        msg = redact_secrets(r.text[:240])
        if "api_key_id_used_as_api_key" in msg or "invalid_api_key" in msg:
            raise RuntimeError(
                "API key ElevenLabs tidak valid (API Key ID terdeteksi atau key salah). "
                "Gunakan Secret API Key yang diawali 'sk_' dari dashboard ElevenLabs."
            )
        raise RuntimeError(f"Gagal mengkloning suara di ElevenLabs (HTTP {r.status_code}): {msg}")

    vid = str((r.json() or {}).get("voice_id") or "").strip()
    if not vid:
        raise RuntimeError("ElevenLabs tidak mengembalikan voice_id")

    meta["elevenlabs_voice_id"] = vid
    db.exec_("UPDATE media_assets SET metadata_json=? WHERE id=?", (json.dumps(meta), asset_id))
    return vid


def synthesize_rvc_tts(text: str, out_dir: Path, language: str = "id") -> Path:
    """Sintesis teks dengan edge-tts lalu konversi timbre ke suara lokal lewat server RVC."""
    clean = " ".join((text or "").split())
    if not clean:
        raise ValueError("Naskah teks yang akan dibacakan tidak boleh kosong")

    cfg = get_rvc_config()
    rvc_url = cfg["rvc_server_url"]
    if not rvc_url:
        raise RuntimeError(
            "Server RVC lokal belum diatur. Isi URL Server RVC (mis. http://127.0.0.1:5050) di Step 4 (Audio)."
        )

    base_voice = cfg["rvc_base_voice"] or None
    base_dir = out_dir / "rvc_base"
    base_audio = narrator.synthesize_tts(clean, base_dir, language=language, voice=base_voice)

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
        raise RuntimeError(f"Tidak bisa terhubung ke server RVC lokal ({rvc_url}): {redact_secrets(str(exc))}") from None

    if r.status_code != 200 or len(r.content) < 256:
        msg = redact_secrets(r.text[:240])
        raise RuntimeError(f"Server RVC lokal gagal (HTTP {r.status_code}): {msg}")

    out_dir.mkdir(parents=True, exist_ok=True)
    is_wav = r.content[:4] == b"RIFF" or "wav" in (r.headers.get("content-type") or "").lower()
    out_file = out_dir / ("cloned_rvc.wav" if is_wav else "cloned_rvc.mp3")
    out_file.write_bytes(r.content)
    return out_file


def synthesize_cloned_tts(text: str, asset_id: str, out_dir: Path, language: str = "id") -> Path:
    """Sintesis teks baru memakai suara kloning (RVC lokal atau ElevenLabs)."""
    clean = " ".join((text or "").split())
    if not clean:
        raise ValueError("Naskah teks yang akan dibacakan tidak boleh kosong")

    if asset_id == "local" or active_cloning_engine() == "rvc":
        return synthesize_rvc_tts(clean, out_dir, language=language)

    key = _require_key()
    voice_id = ensure_cloned_voice_id(asset_id)

    out_dir.mkdir(parents=True, exist_ok=True)
    out_mp3 = out_dir / "cloned_tts.mp3"
    with httpx.Client(timeout=60) as client:
        r = client.post(
            f"{ELEVENLABS_API}/text-to-speech/{voice_id}",
            headers={"xi-api-key": key, "Accept": "audio/mpeg", "Content-Type": "application/json"},
            json={
                "text": clean,
                "model_id": "eleven_multilingual_v2",
                "voice_settings": {"stability": 0.45, "similarity_boost": 0.80},
            },
        )
    if r.status_code != 200 or len(r.content) < 256:
        msg = redact_secrets(r.text[:240])
        raise RuntimeError(f"ElevenLabs TTS gagal (HTTP {r.status_code}): {msg}")

    out_mp3.write_bytes(r.content)
    return out_mp3
