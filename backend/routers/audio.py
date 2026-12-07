"""Endpoint Extract Suara dari Video (file lokal & URL YouTube) untuk AryoClip."""
from __future__ import annotations

import subprocess
import tempfile
from pathlib import Path
from typing import Literal
from urllib.parse import urlparse

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
from pydantic import BaseModel

import config
import db

router = APIRouter(tags=["Audio Extractor"])


def _audio_dir() -> Path:
    d = config.DATA / "extracted_audio"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _download_youtube_audio(url: str, work_dir: Path) -> tuple[Path, str]:
    import yt_dlp  # noqa: PLC0415

    opts: dict = {
        "format": "bestaudio/best",
        "noplaylist": True,
        "quiet": True,
        "no_warnings": True,
        "remote_components": ["ejs:github"],
        "socket_timeout": 30,
        "retries": 10,
        "fragment_retries": 10,
        "outtmpl": str(work_dir / "yt_src.%(ext)s"),
    }
    ff_dir = Path(config.FFMPEG).parent
    if ff_dir.is_dir():
        opts["ffmpeg_location"] = str(ff_dir)
    try:
        import db  # noqa: PLC0415
        import fetch  # noqa: PLC0415

        st_cur = db.get_settings()
        ck_mode = st_cur.get("cookies_mode") or "off"
        ck_browser = st_cur.get("cookies_browser") or "firefox"
        if ck_mode == "file" and config.COOKIES_FILE.is_file():
            opts["cookiefile"] = str(config.COOKIES_FILE)
        elif ck_mode == "browser" and ck_browser in fetch.COOKIES_BROWSERS:
            opts["cookiesfrombrowser"] = (ck_browser,)
    except Exception:  # noqa: BLE001
        pass

    try:
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=True)
    except Exception as exc:  # noqa: BLE001
        import fetch  # noqa: PLC0415
        if fetch._is_network_error(str(exc)):
            with yt_dlp.YoutubeDL({**opts, "source_address": "0.0.0.0"}) as ydl:
                info = ydl.extract_info(url, download=True)
        else:
            raise
    title = str((info or {}).get("title") or "youtube_audio").strip()
    files = [p for p in work_dir.glob("yt_src.*") if p.is_file() and p.stat().st_size > 0]
    if not files:
        raise RuntimeError("yt-dlp tidak menghasilkan file audio")
    return files[0], title


def extract_audio_from_video(
    video_path: Path,
    out_path: Path,
    fmt: str = "mp3",
    bitrate: str = "192k",
    denoise: bool = False,
) -> Path:
    if not video_path.is_file():
        raise FileNotFoundError(f"Video tidak ditemukan: {video_path}")
    out_path.parent.mkdir(parents=True, exist_ok=True)

    cmd = [str(config.FFMPEG), "-y", "-i", str(video_path), "-vn"]
    if denoise:
        cmd.extend(["-af", "highpass=f=80,afftdn=nf=-25"])
    if fmt == "wav":
        cmd.extend(["-c:a", "pcm_s16le", "-ar", "48000"])
    elif fmt == "m4a":
        cmd.extend(["-c:a", "aac", "-b:a", bitrate, "-ar", "48000", "-movflags", "+faststart"])
    else:
        cmd.extend(["-c:a", "libmp3lame", "-b:a", bitrate, "-ar", "44100"])
    cmd.append(str(out_path))

    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=300, creationflags=config.NO_WINDOW)
    if proc.returncode != 0 or not out_path.is_file() or out_path.stat().st_size == 0:
        raise RuntimeError(f"FFmpeg gagal mengekstrak audio: {proc.stderr[-300:]}")
    return out_path


class AudioExtractIn(BaseModel):
    file_path: str | None = None
    url: str | None = None
    fmt: Literal["mp3", "wav", "m4a"] = "mp3"
    bitrate: Literal["128k", "192k", "320k"] = "192k"
    denoise: bool = False


@router.post("/audio/extract")
def extract_audio_route(body: AudioExtractIn):
    from routers.sessions import _check_local_file  # noqa: PLC0415

    raw_url = (body.url or "").strip()
    raw_file = (body.file_path or "").strip()
    if not raw_url and not raw_file:
        raise HTTPException(400, "Pilih file video atau masukkan link YouTube")

    eid = db.new_id()[:8]
    with tempfile.TemporaryDirectory(prefix="aryoclip-aud-") as td:
        try:
            if raw_url:
                parsed = urlparse(raw_url)
                if parsed.scheme not in ("http", "https") or not parsed.netloc:
                    raise HTTPException(400, "Link YouTube tidak valid (harus http:// atau https://)")
                src, raw_stem = _download_youtube_audio(raw_url, Path(td))
            else:
                src = Path(_check_local_file(raw_file))
                raw_stem = src.stem

            stem = "".join(ch if ch.isalnum() or ch in ("-", "_") else "_" for ch in raw_stem).strip("_")[:40] or "audio"
            out_name = f"{stem}_{eid}.{body.fmt}"
            out_path = _audio_dir() / out_name
            extract_audio_from_video(src, out_path, fmt=body.fmt, bitrate=body.bitrate, denoise=body.denoise)
        except HTTPException:
            raise
        except Exception as exc:  # noqa: BLE001
            raise HTTPException(500, f"Gagal mengekstrak suara: {exc}") from None

    return {
        "id": eid,
        "filename": out_name,
        "output_path": str(out_path),
        "download_url": f"/audio/download/{out_name}",
        "size_bytes": out_path.stat().st_size,
        "fmt": body.fmt,
    }


@router.get("/audio/download/{fname}")
def download_extracted_audio(fname: str):
    base = _audio_dir().resolve()
    target = (base / Path(fname).name).resolve()
    if target.parent != base or not target.is_file():
        raise HTTPException(404, "File audio tidak ditemukan")
    media = {
        ".mp3": "audio/mpeg",
        ".wav": "audio/wav",
        ".m4a": "audio/mp4",
    }.get(target.suffix.lower(), "application/octet-stream")
    return FileResponse(
        target,
        media_type=media,
        headers={"Content-Disposition": f'attachment; filename="{target.name}"'},
    )


def _probe_audio_duration(path: Path) -> float:
    proc = subprocess.run(
        [
            str(config.FFPROBE),
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(path),
        ],
        capture_output=True,
        text=True,
        creationflags=config.NO_WINDOW,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"ffprobe gagal membaca audio: {proc.stderr[-250:]}")
    try:
        dur = float((proc.stdout or "").strip())
    except ValueError:
        dur = 0.0
    if dur <= 0:
        raise RuntimeError("Durasi audio tidak valid atau file tidak memiliki track audio")
    return dur


def _fmt_ts(sec: float) -> str:
    total = max(0, int(sec))
    h, rem = divmod(total, 3600)
    m, s = divmod(rem, 60)
    if h > 0:
        return f"{h:02d}:{m:02d}:{s:02d}"
    return f"{m:02d}:{s:02d}"


class AudioTranscribeIn(BaseModel):
    file_path: str
    language: str | None = None
    mode: Literal["auto", "online", "offline"] = "auto"


@router.post("/audio/transcribe")
def transcribe_audio_route(body: AudioTranscribeIn):
    import keys  # noqa: PLC0415
    from proc import Job  # noqa: PLC0415
    from routers.sessions import _check_local_file  # noqa: PLC0415
    from transcribe import transcribe_online  # noqa: PLC0415

    src = Path(_check_local_file(body.file_path))
    dur = _probe_audio_duration(src)

    settings = db.get_settings()
    mode = body.mode
    if mode == "auto":
        mode = (settings.get("transcribe_mode") or "offline").lower()
    lang = body.language if body.language in ("id", "en") else None

    job = Job()

    def _emit(*_args, **_kwargs):
        return None

    with tempfile.TemporaryDirectory(prefix="aryoclip-stt-") as td:
        if mode in ("online", "groq"):
            key = keys.get("groq")
            if not key:
                raise HTTPException(
                    400,
                    "API key Groq belum diisi. Buka Pengaturan untuk mengisi key Groq, atau pilih mode Offline (Whisper).",
                )
            try:
                tr = transcribe_online(src, dur, Path(td), key, lang, job, _emit)
            except HTTPException:
                raise
            except Exception as exc:  # noqa: BLE001
                raise HTTPException(500, f"Transkrip online gagal: {exc}") from None
        else:
            import whisper_local  # noqa: PLC0415

            w_model = settings.get("whisper_model") or "small"
            if not whisper_local.installed(w_model):
                raise HTTPException(
                    400,
                    f"Model offline '{w_model}' belum diunduh. Buka Pengaturan > Transkrip untuk mengunduh, atau pilih mode Online (Groq).",
                )
            try:
                tr = whisper_local.transcribe_offline(src, dur, w_model, lang, job, _emit)
            except HTTPException:
                raise
            except Exception as exc:  # noqa: BLE001
                raise HTTPException(500, f"Transkrip offline gagal: {exc}") from None

    segments = tr.get("segments") or []
    words = tr.get("words") or []
    if segments:
        full_text = "\n".join((s.get("text") or "").strip() for s in segments if (s.get("text") or "").strip())
        ts_text = "\n".join(
            f"[{_fmt_ts(float(s.get('s') or 0))}] {(s.get('text') or '').strip()}"
            for s in segments
            if (s.get("text") or "").strip()
        )
    else:
        full_text = " ".join((w.get("t") or "").strip() for w in words if (w.get("t") or "").strip())
        ts_text = full_text

    return {
        "text": full_text,
        "text_with_timestamps": ts_text,
        "segments": segments,
        "language": tr.get("language"),
        "engine": tr.get("engine"),
        "duration_s": round(dur, 2),
    }
