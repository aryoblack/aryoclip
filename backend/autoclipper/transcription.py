"""Unified Transcription Module untuk AI Auto Clipper (Faster-Whisper lokal, Groq STT, OpenAI Whisper API)."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from autoclipper.ai_provider import AutoClipperAIProvider
from autoclipper import settings as ac_settings
from config import COOKIES_FILE
import db
from fetch import download
import keys
import pipeline
from proc import Job, probe
from transcribe import extract_audio, transcribe_online


def acquire_session_media(session_id: str, job: Job | None = None, on_progress: Any = None) -> dict[str, Any]:
    """Pastikan file video sesi sudah terunduh/terprobing (untuk URL maupun file lokal)."""
    sess = db.one("SELECT * FROM sessions WHERE id=?", (session_id,))
    if not sess:
        raise KeyError("Sesi tidak ditemukan")
    j = job or Job()
    work = pipeline.work_dir(session_id, sess["output_dir"])
    work.mkdir(parents=True, exist_ok=True)

    src_path = Path(sess["source_path"]) if sess.get("source_path") else None
    if sess["source_type"] == "url" and (not src_path or not src_path.is_file()):
        st_cur = db.get_settings()
        ck_mode = st_cur.get("cookies_mode") or "off"
        ck_browser = st_cur.get("cookies_browser") or "firefox"

        def _ev(kind: str, **d: Any) -> None:
            if on_progress and kind == "progress":
                on_progress(float(d.get("pct") or 0), d.get("detail") or "Mengunduh video sumber")

        got = download(
            sess["source_url"],
            work,
            "1080p",
            j,
            _ev,
            language=sess.get("language"),
            cookies_mode=ck_mode,
            cookies_browser=ck_browser,
            cookies_file=COOKIES_FILE,
        )
        src_path = Path(got["path"])
        info = probe(src_path)
        db.update(
            "sessions",
            session_id,
            {
                "source_path": str(src_path),
                "title": got.get("title") or sess.get("title"),
                "duration_s": info["duration"],
                "width": info["width"],
                "height": info["height"],
                "fps": info["fps"],
                "heatmap": json.dumps(got.get("heatmap") or []),
            },
        )
    else:
        if not src_path or not src_path.is_file():
            raise FileNotFoundError(f"File video sumber tidak ditemukan: {src_path}")
        if not sess.get("duration_s") or not sess.get("width"):
            info = probe(src_path)
            db.update(
                "sessions",
                session_id,
                {
                    "duration_s": info["duration"],
                    "width": info["width"],
                    "height": info["height"],
                    "fps": info["fps"],
                },
            )
    return db.one("SELECT * FROM sessions WHERE id=?", (session_id,)) or {}


def ensure_session_transcript(
    session_id: str,
    engine_mode: str | None = None,
    force: bool = False,
    job: Job | None = None,
    on_progress: Any = None,
) -> dict[str, Any]:
    """Pastikan transkrip sesi tersedia di tabel `transcripts` (offline / groq / openai)."""
    existing = db.one("SELECT * FROM transcripts WHERE session_id=?", (session_id,))
    if existing and not force:
        return existing

    sess = acquire_session_media(session_id, job=job, on_progress=on_progress)
    src = Path(sess["source_path"])
    dur = float(sess.get("duration_s") or probe(src)["duration"])
    work = pipeline.work_dir(session_id, sess["output_dir"])
    work.mkdir(parents=True, exist_ok=True)
    j = job or Job()

    mode = (engine_mode or ac_settings.get_ac_settings().get("whisper_engine") or sess.get("transcribe_mode") or "offline").lower()

    def _ev(kind: str, **d: Any) -> None:
        if on_progress and kind == "progress":
            on_progress(float(d.get("pct") or 0), d.get("detail") or "Transkripsi audio")

    if mode == "openai":
        mp3 = work / "ac_whisper_openai.mp3"
        extract_audio(src, mp3, 0.0, min(dur, 1500.0), j)
        tr = AutoClipperAIProvider().transcribe_whisper_api(mp3, language=sess.get("language"), session_id=session_id)
    elif mode in ("groq", "online"):
        tr = transcribe_online(src, dur, work, keys.get("groq"), sess.get("language"), j, _ev)
    else:
        from whisper_local import transcribe_offline  # noqa: PLC0415

        w_model = db.get_settings().get("whisper_model") or "small"
        tr = transcribe_offline(src, dur, w_model, sess.get("language"), j, _ev)

    db.exec_(
        "INSERT OR REPLACE INTO transcripts (session_id, engine, words, segments, created_at) VALUES (?,?,?,?,?)",
        (session_id, tr["engine"], json.dumps(tr["words"]), json.dumps(tr["segments"]), db.now()),
    )
    if tr.get("language") and not sess.get("language"):
        db.update("sessions", session_id, {"language": tr["language"]})
    return db.one("SELECT * FROM transcripts WHERE session_id=?", (session_id,)) or {}
