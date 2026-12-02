"""Endpoint Auto-Narasi Video Hening untuk AryoClip."""
from __future__ import annotations

import tempfile
from pathlib import Path
from typing import Literal

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse, Response
from pydantic import BaseModel

import config
import db
import narrator
import styles

router = APIRouter(tags=["Silent Video Narrator"])


def _narrate_dir() -> Path:
    d = config.DATA / "narrated"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _check_video_path(raw: str) -> Path:
    from routers.sessions import _check_local_file  # noqa: PLC0415

    return Path(_check_local_file(raw))


class NarrateScriptIn(BaseModel):
    file_path: str
    topic: str = ""
    language: Literal["id", "en"] = "id"


@router.post("/narrate/script")
def make_narration_script(body: NarrateScriptIn):
    src = _check_video_path(body.file_path)
    dur = narrator.probe_duration(src)
    frames = narrator.extract_keyframes(src, count=4)
    st = db.get_settings()
    provider = st.get("provider") or "groq"
    model = st.get("model") or "llama-3.3-70b-versatile"
    script = narrator.generate_narration_script(frames, body.topic, body.language, dur, provider, model)
    return {"script": script, "duration_s": round(dur, 1), "frames_used": len(frames)}


class NarrateRenderIn(BaseModel):
    file_path: str
    script: str
    language: Literal["id", "en"] = "id"
    aspect: Literal["9:16", "16:9"] = "9:16"
    style_id: str | None = None


@router.post("/narrate/render")
def render_narration(body: NarrateRenderIn):
    src = _check_video_path(body.file_path)
    script = (body.script or "").strip()
    if not script:
        raise HTTPException(400, "Naskah narasi tidak boleh kosong")

    st_id = body.style_id or db.get_settings().get("caption_style_id") or styles.DEFAULT_ID
    style = styles.get(st_id) or styles.get(styles.DEFAULT_ID)
    job_id = db.new_id()[:8]
    out_dir = _narrate_dir()
    out_mp4 = out_dir / f"narrated_{job_id}.mp4"
    out_srt = out_dir / f"narrated_{job_id}.srt"

    with tempfile.TemporaryDirectory(prefix="aryoclip-nar-") as td:
        td_path = Path(td)
        try:
            audio_path = narrator.synthesize_tts(script, td_path / "tts", language=body.language)
            audio_dur = narrator.probe_duration(audio_path)
            words = narrator.build_timed_words(script, audio_dur)
            _, srt_text = narrator.render_narrated_video(
                src, audio_path, words, out_mp4, td_path / "work", style=style, aspect=body.aspect
            )
            out_srt.write_text(srt_text, encoding="utf-8")
        except Exception as exc:  # noqa: BLE001
            raise HTTPException(500, f"Gagal membuat narasi video: {exc}") from None

    return {
        "id": job_id,
        "output_path": str(out_mp4),
        "video_url": f"/narrate/video/{out_mp4.name}",
        "srt_url": f"/narrate/srt/{out_srt.name}",
        "words_count": len(words),
    }


def _safe_narrated_file(fname: str) -> Path:
    base = _narrate_dir().resolve()
    target = (base / Path(fname).name).resolve()
    if target.parent != base or not target.is_file():
        raise HTTPException(404, "File tidak ditemukan")
    return target


@router.get("/narrate/video/{fname}")
def get_narrated_video(fname: str):
    return FileResponse(_safe_narrated_file(fname), media_type="video/mp4")


@router.get("/narrate/srt/{fname}")
def get_narrated_srt(fname: str):
    p = _safe_narrated_file(fname)
    return Response(
        p.read_bytes(),
        media_type="text/plain; charset=utf-8",
        headers={"Content-Disposition": f'attachment; filename="{p.name}"'},
    )
