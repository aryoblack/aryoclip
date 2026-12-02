"""Endpoint pengaturan aplikasi, AI providers, API keys, whisper models, watermark, BGM, dan cookies."""
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlparse

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
from pydantic import BaseModel

import config
import db
import keys
import pipeline
from ai_providers import get_provider
from config import COOKIES_FILE, FFMPEG, PROVIDERS
from server_util import run
from variants import Resolution

router = APIRouter(tags=["Settings & AI Providers"])


class WatermarkIn(BaseModel):
    mode: str = "off"
    text: str = ""
    position: str = "tr"
    opacity: float = 0.85
    size: float = 0.18


class BgmIn(BaseModel):
    enabled: bool = False
    volume: float = 0.18
    ducking: bool = True


class SettingsIn(BaseModel):
    transcribe_mode: str | None = None
    whisper_model: str | None = None
    whisper_device: str | None = None
    video_encoder: str | None = None
    audio_normalize: bool | None = None
    audio_denoise: bool | None = None
    custom_base_url: str | None = None
    watermark: WatermarkIn | None = None
    bgm: BgmIn | None = None
    cookies_mode: str | None = None
    cookies_browser: str | None = None
    caption_style_id: str | None = None
    provider: str | None = None
    model: str | None = None
    output_dir: str | None = None
    clip_count: int | None = None
    clip_duration: str | None = None
    resolution: Resolution | None = None
    welcome_seen: bool | None = None


@router.get("/settings")
def get_settings():
    import fetch
    import hwaccel
    import whisper_local
    st = db.get_settings()
    st["output_dir_effective"] = str(pipeline.output_root())
    st["watermark_image"] = pipeline.WATERMARK_IMG.exists()
    st["bgm_audio"] = pipeline.BGM_AUDIO.exists()
    st["cookies_file"] = fetch.cookies_file_info(COOKIES_FILE)
    st["whisper"] = whisper_local.status()
    st["whisper_cuda"] = whisper_local._has_cuda()
    st["hwaccel"] = hwaccel.detect_encoders()
    return {"settings": st, "keys": keys.status(PROVIDERS), "providers": PROVIDERS}


@router.put("/settings")
def put_settings(body: SettingsIn):
    import fetch
    data = body.model_dump(exclude_unset=True)
    if "resolution" in data and data["resolution"] is None:
        raise HTTPException(400, "Pilih resolusi video")
    if "provider" in data and data["provider"] not in PROVIDERS:
        raise HTTPException(400, "provider tidak dikenal")
    if "transcribe_mode" in data and data["transcribe_mode"] not in ("online", "offline"):
        raise HTTPException(400, "mode transkrip tidak dikenal")
    if "cookies_mode" in data and data["cookies_mode"] not in fetch.COOKIES_MODES:
        raise HTTPException(400, "mode cookies tidak dikenal")
    if "cookies_browser" in data and data["cookies_browser"] not in fetch.COOKIES_BROWSERS:
        raise HTTPException(400, "browser cookies tidak dikenal")
    if "whisper_model" in data:
        import whisper_local
        if data["whisper_model"] not in whisper_local.MODELS:
            raise HTTPException(400, "model tidak dikenal")
    if "whisper_device" in data and data["whisper_device"] not in ("auto", "cpu", "cuda"):
        raise HTTPException(400, "device whisper tidak dikenal")
    if "video_encoder" in data and data["video_encoder"] not in ("auto", "cpu", "nvenc", "qsv", "amf", "videotoolbox"):
        raise HTTPException(400, "encoder video tidak dikenal")
    if "custom_base_url" in data:
        u = (data["custom_base_url"] or "").strip().rstrip("/")
        parsed = urlparse(u)
        if parsed.scheme not in ("http", "https") or not parsed.netloc or parsed.username or parsed.password:
            raise HTTPException(400, "Base URL harus berupa URL http:// atau https:// yang valid tanpa kredensial")
        data["custom_base_url"] = u
    if body.watermark is not None:
        data["watermark"] = w = body.watermark.model_dump()
        if w["mode"] not in ("off", "text", "image") or w["position"] not in ("tl", "tr", "bl", "br"):
            raise HTTPException(400, "pengaturan watermark tidak valid")
        w["opacity"] = max(0.05, min(1.0, float(w["opacity"])))
        w["size"] = max(0.05, min(0.5, float(w["size"])))
        w["text"] = (w["text"] or "")[:60]
    if body.bgm is not None:
        data["bgm"] = b = body.bgm.model_dump()
        b["volume"] = max(0.02, min(0.80, float(b["volume"])))
        b["enabled"] = bool(b["enabled"])
        b["ducking"] = bool(b["ducking"])
    if data.get("output_dir"):
        p = Path(data["output_dir"])
        try:
            p.mkdir(parents=True, exist_ok=True)
            (p / ".aryoclip-write-test").write_text("ok")
            (p / ".aryoclip-write-test").unlink()
        except OSError as e:
            raise HTTPException(400, f"Folder output tidak bisa ditulis: {e}") from None
    for k, v in data.items():
        db.set_setting(k, v)
    return get_settings()


class KeyIn(BaseModel):
    key: str


@router.put("/settings/keys/{provider}")
def put_key(provider: str, body: KeyIn):
    if provider not in PROVIDERS:
        raise HTTPException(404, "provider tidak dikenal")
    keys.set_(provider, body.key)
    return {"ok": True, "keys": keys.status(PROVIDERS)}


class CookiesIn(BaseModel):
    content: str


@router.put("/settings/cookies")
def put_cookies(body: CookiesIn):
    """Simpan file Netscape cookies.txt ke folder data lokal (tidak pernah diekspos ulang)."""
    import fetch
    raw = body.content or ""
    if len(raw.encode("utf-8", errors="ignore")) > 5 * 1024 * 1024:
        raise HTTPException(400, "File cookies.txt terlalu besar (maks 5 MB).")
    ok, total, yt, msg = fetch.validate_cookies_text(raw)
    if not ok:
        raise HTTPException(400, msg)
    COOKIES_FILE.parent.mkdir(parents=True, exist_ok=True)
    COOKIES_FILE.write_text(raw, encoding="utf-8")
    if os.name != "nt":
        try:
            os.chmod(COOKIES_FILE, 0o600)
        except OSError:
            pass
    db.set_setting("cookies_mode", "file")
    return {"ok": True, "message": msg, "yt_entries": yt, "entries": total, "cookies_file": fetch.cookies_file_info(COOKIES_FILE)}


@router.delete("/settings/cookies")
def delete_cookies():
    import fetch
    COOKIES_FILE.unlink(missing_ok=True)
    if db.get_settings().get("cookies_mode") == "file":
        db.set_setting("cookies_mode", "off")
    return {"ok": True, "cookies_file": fetch.cookies_file_info(COOKIES_FILE)}


@router.post("/settings/test-cookies")
def test_cookies():
    import fetch
    st = db.get_settings()
    return fetch.test_cookies_config(st.get("cookies_mode") or "off", st.get("cookies_browser") or "firefox", COOKIES_FILE)


class PathIn(BaseModel):
    path: str


def _resolve_allowed_media_path(raw_path: str) -> Path:
    src = Path(raw_path).resolve()
    if config.WEB:
        uploads = (config.DATA / "uploads").resolve()
        try:
            src.relative_to(uploads)
        except ValueError:
            raise HTTPException(403, "Akses path lokal ditolak pada mode Web") from None
    if not src.is_file():
        raise HTTPException(400, "File tidak ditemukan")
    return src


@router.put("/settings/watermark-image")
def put_watermark_image(body: PathIn):
    """Salin gambar logo ke folder data sebagai PNG (ffmpeg mengonversi JPG/WEBP/PNG)."""
    src = _resolve_allowed_media_path(body.path)
    with TemporaryDirectory(dir=pipeline.WATERMARK_IMG.parent) as directory:
        logo = Path(directory) / "watermark.png"
        ok, out = run([FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", src, "-frames:v", "1",
                       "-vf", "scale='min(1200,iw)':-2", logo])
        if not ok:
            raise HTTPException(400, f"Gambar tidak bisa dibaca: {out[-200:]}")
        logo.replace(pipeline.WATERMARK_IMG)
    return {"ok": True}


@router.get("/settings/watermark-image")
def get_watermark_image():
    if not pipeline.WATERMARK_IMG.exists():
        raise HTTPException(404, "belum ada logo")
    return FileResponse(pipeline.WATERMARK_IMG, media_type="image/png")


@router.put("/settings/bgm-audio")
def put_bgm_audio(body: PathIn):
    """Konversi dan simpan file musik latar (BGM) ke DATA/bgm.mp3."""
    src = _resolve_allowed_media_path(body.path)
    pipeline.BGM_AUDIO.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=pipeline.BGM_AUDIO.parent) as directory:
        out = Path(directory) / "bgm.mp3"
        ok, err = run([FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", src,
                       "-vn", "-ac", "2", "-ar", "44100", "-c:a", "libmp3lame", "-b:a", "128k", out])
        if not ok:
            raise HTTPException(400, f"Audio tidak bisa dibaca: {err[-200:]}")
        out.replace(pipeline.BGM_AUDIO)
    return {"ok": True}


@router.delete("/settings/bgm-audio")
def delete_bgm_audio():
    pipeline.BGM_AUDIO.unlink(missing_ok=True)
    bgm = dict(db.get_settings().get("bgm") or {})
    bgm["enabled"] = False
    db.set_setting("bgm", bgm)
    return {"ok": True}


@router.post("/models/whisper/{name}/download")
def whisper_download(name: str):
    import whisper_local
    try:
        whisper_local.start_download(name)
    except ValueError as e:
        raise HTTPException(404, str(e)) from None
    return whisper_local.status()


@router.delete("/models/whisper/{name}")
def whisper_delete(name: str):
    import whisper_local
    whisper_local.delete(name)
    return whisper_local.status()


@router.get("/models/whisper")
def whisper_status():
    import whisper_local
    return whisper_local.status()


def _filter_provider_models(provider: str, data: list) -> list[str]:
    import re
    defaults = list(PROVIDERS[provider]["models"])
    raw_ids = []
    for item in data or []:
        if not isinstance(item, dict):
            continue
        mid = str(item.get("id") or "").strip()
        if not mid:
            continue
        if provider == "gemini" and mid.startswith("models/"):
            mid = mid[7:]
        raw_ids.append(mid)

    seen = set()
    uniq = []
    for m in raw_ids:
        if m not in seen:
            seen.add(m)
            uniq.append(m)

    if provider == "gemini":
        skip = ("embedding", "imagen", "veo", "aqa", "tts", "whisper", "audio", "lyria",
                "robotics", "computer-use", "live", "tuning", "image-generation", "deep-research")
        filtered = [
            m for m in uniq
            if m.lower().startswith(("gemini-", "gemma-")) and not any(s in m.lower() for s in skip)
        ]

        def _gem_key(m: str):
            ml = m.lower()
            is_gem = 0 if ml.startswith("gemini-") else 1
            nums = [int(x) for x in re.findall(r"\d+", ml)[:2]]
            ver = tuple(-n for n in (nums + [0, 0])[:2])
            is_preview = 1 if any(t in ml for t in ("preview", "exp", "001", "002")) else 0
            tier = 0 if "flash" in ml and "lite" not in ml else 1 if "flash-lite" in ml else 2 if "pro" in ml else 3
            return (is_gem, ver, is_preview, tier, ml)

        filtered.sort(key=_gem_key)
        return filtered or defaults

    if provider == "groq":
        skip = ("whisper", "playai-tts", "orpheus", "prompt-guard", "llama-guard", "safeguard")
        filtered = [m for m in uniq if not any(s in m.lower() for s in skip)]
        prioritized = [m for m in defaults if m in filtered]
        rest = sorted(m for m in filtered if m not in prioritized)
        return (prioritized + rest) or defaults

    if provider == "openrouter":
        free_models = sorted(m for m in uniq if m.endswith(":free"))
        others = [m for m in uniq if not m.endswith(":free")]
        out = []
        for m in defaults + free_models[:40] + others[:40]:
            if m not in out:
                out.append(m)
        return out or defaults

    return uniq or defaults


@router.get("/settings/models/{provider}")
def list_provider_models(provider: str, base_url: str | None = None):
    """Ambil daftar model chat yang tersedia langsung dari API key pengguna atau endpoint custom."""
    if provider not in PROVIDERS:
        raise HTTPException(404, "provider tidak dikenal")
    ok, items, msg = get_provider(provider).list_models(keys.get(provider), base_url_override=base_url)
    if not ok:
        return {"ok": False, "models": items, "source": "default", "message": msg}
    models = _filter_provider_models(provider, items)
    return {"ok": True, "models": models, "source": "api", "count": len(models)}


@router.post("/settings/test-key/{provider}")
def test_key(provider: str):
    if provider not in PROVIDERS:
        raise HTTPException(404, "provider tidak dikenal")
    return get_provider(provider).test_connection(keys.get(provider))
