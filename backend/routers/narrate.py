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
    narration_style: str = "Casual"


@router.post("/narrate/script")
def make_narration_script(body: NarrateScriptIn):
    src = _check_video_path(body.file_path)
    dur = narrator.probe_duration(src)
    frame_count = 8 if dur >= 30 else 6
    frames = narrator.extract_keyframes(src, count=frame_count)
    st = db.get_settings()
    provider = st.get("provider") or "groq"
    model = st.get("model") or "llama-3.3-70b-versatile"
    topic = body.topic.strip()
    if body.narration_style and body.narration_style != "Casual":
        topic = f"{topic} (Gaya narasi: {body.narration_style})".strip()
    script, vision_used, note = narrator.generate_narration_script(
        frames, topic, body.language, dur, provider, model
    )
    return {
        "script": script,
        "duration_s": round(dur, 1),
        "frames_used": len(frames),
        "vision_used": vision_used,
        "note": note,
    }


def _synthesize_for_narrate(text: str, out_dir: Path, language: str = "id", voice: str | None = None) -> Path:
    v = (voice or "").strip()
    if v.startswith("profile:"):
        from voice_studio import profiles, tts_providers  # noqa: PLC0415

        pid = v.split(":", 1)[1].strip()
        prof = profiles.get_profile(pid)
        prov = tts_providers.get_voice_provider(prof.get("provider"))
        return prov.synthesize(text, out_dir, language=language, profile=prof)
    return narrator.synthesize_tts(text, out_dir, language=language, voice=voice)


class NarrateSampleIn(BaseModel):
    text: str = ""
    language: Literal["id", "en"] = "id"
    voice: str | None = None


@router.get("/narrate/voices")
def get_narrate_voices():
    voices: list[dict] = []
    try:
        from voice_studio import profiles  # noqa: PLC0415

        for p in profiles.list_profiles():
            voices.append({
                "id": f"profile:{p['id']}",
                "label": f"Profil Suara: {p['name']} ({p['provider']})",
                "language": p.get("language") or "id",
                "engine": p.get("provider") or "edge-tts",
            })
    except Exception:  # noqa: BLE001
        pass
    voices.extend(narrator.list_tts_voices())
    return {"voices": voices}


@router.post("/narrate/sample")
def make_narrate_sample(body: NarrateSampleIn):
    sample_text = (body.text or "").strip()
    if not sample_text:
        sample_text = (
            "Halo, ini adalah contoh suara narasi otomatis dari AryoClip."
            if body.language == "id"
            else "Hello, this is a voice narration sample from AryoClip."
        )
    sample_text = " ".join(sample_text.split()[:25])
    sid = db.new_id()[:8]
    out_dir = _narrate_dir()
    with tempfile.TemporaryDirectory(prefix="aryoclip-sample-") as td:
        try:
            audio = _synthesize_for_narrate(sample_text, Path(td), language=body.language, voice=body.voice)
        except KeyError:
            raise HTTPException(404, "Profil suara tidak ditemukan") from None
        except PermissionError as exc:
            raise HTTPException(403, str(exc)) from None
        except Exception as exc:  # noqa: BLE001
            raise HTTPException(400, str(exc)) from None
        target = out_dir / f"sample_{sid}{audio.suffix}"
        target.write_bytes(audio.read_bytes())
    return {"audio_url": f"/narrate/audio/{target.name}", "voice": body.voice}


class NarrateRenderIn(BaseModel):
    file_path: str
    script: str = ""
    audio_path: str | None = None
    language: Literal["id", "en"] = "id"
    voice: str | None = None
    aspect: Literal["9:16", "16:9"] = "9:16"
    style_id: str | None = None


@router.post("/narrate/render")
def render_narration(body: NarrateRenderIn):
    src = _check_video_path(body.file_path)
    script = (body.script or "").strip()
    custom_audio = _check_video_path(body.audio_path) if (body.audio_path or "").strip() else None
    if not custom_audio and not script:
        raise HTTPException(400, "Isi naskah narasi atau pilih file suara sendiri")

    st_cfg = db.get_settings()
    st_id = body.style_id or st_cfg.get("caption_style_id") or styles.DEFAULT_ID
    style = styles.get(st_id) or styles.get(styles.DEFAULT_ID)
    job_id = db.new_id()[:8]
    out_dir = _narrate_dir()
    out_mp4 = out_dir / f"narrated_{job_id}.mp4"
    out_srt = out_dir / f"narrated_{job_id}.srt"

    with tempfile.TemporaryDirectory(prefix="aryoclip-nar-") as td:
        td_path = Path(td)
        try:
            if custom_audio:
                audio_path = custom_audio
                audio_dur = narrator.probe_duration(audio_path)
                words = []
                try:
                    import whisper_local  # noqa: PLC0415
                    from proc import Job  # noqa: PLC0415

                    tr = whisper_local.transcribe_offline(
                        audio_path,
                        audio_dur,
                        st_cfg.get("whisper_model") or "small",
                        body.language,
                        Job(),
                        lambda *a: None,
                    )
                    words = tr.get("words") or []
                except Exception:  # noqa: BLE001
                    words = []
                if not words and script:
                    words = narrator.build_timed_words(script, audio_dur)
            else:
                audio_path = _synthesize_for_narrate(script, td_path / "tts", language=body.language, voice=body.voice)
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


@router.get("/narrate/audio/{fname}")
def get_narrated_audio(fname: str):
    p = _safe_narrated_file(fname)
    media = "audio/mpeg" if p.suffix.lower() == ".mp3" else "audio/wav"
    return FileResponse(p, media_type=media)


@router.get("/narrate/srt/{fname}")
def get_narrated_srt(fname: str):
    p = _safe_narrated_file(fname)
    return Response(
        p.read_bytes(),
        media_type="text/plain; charset=utf-8",
        headers={"Content-Disposition": f'attachment; filename="{p.name}"'},
    )
