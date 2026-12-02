"""Endpoint sesi, proyek, antrean batch, event SSE, dan status aktif."""
import asyncio
import json
from pathlib import Path
from typing import Annotated

from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse, StreamingResponse
from pydantic import BaseModel, Field

import config
import db
import pipeline
from variants import Format, Resolution

router = APIRouter(tags=["Sessions & Processing"])

GamingSplit = Annotated[float, Field(ge=0.25, le=0.60, allow_inf_nan=False)]
FORMATS = {"face916", "blurbg916", "square", "landscape", "gaming916"}
CLIP_DURATIONS = {"30", "60", "90", "30-60", "60-90"}
SUBTITLE_LANGS = {"", "id", "en", "ms", "ja", "ko"}


class SessionIn(BaseModel):
    url: str | None = None
    file_path: str | None = None
    provider: str | None = None
    model: str | None = None
    clip_count: int | None = None
    clip_duration: str | None = None
    format: Format | None = None
    resolution: Resolution | None = None
    subtitle_on: bool = True
    subtitle_lang: str | None = None
    gaming_split: GamingSplit | None = None
    language: str | None = None
    caption_style_id: str | None = None
    title_overlay: bool = False
    hook_clip_on: bool = False
    prompt: str | None = None
    compile_mode: bool = False


class SessionBatchIn(BaseModel):
    urls: list[str] = Field(default_factory=list, max_length=20)
    file_paths: list[str] = Field(default_factory=list, max_length=20)
    provider: str | None = None
    model: str | None = None
    clip_count: int | None = None
    clip_duration: str | None = None
    format: Format | None = None
    resolution: Resolution | None = None
    subtitle_on: bool = True
    subtitle_lang: str | None = None
    gaming_split: GamingSplit | None = None
    language: str | None = None
    caption_style_id: str | None = None
    title_overlay: bool = False
    hook_clip_on: bool = False
    prompt: str | None = None
    compile_mode: bool = False


def _validate_session_opts(body):
    if body.format and body.format not in FORMATS:
        raise HTTPException(400, "format tidak dikenal")
    if body.clip_duration and body.clip_duration not in CLIP_DURATIONS:
        raise HTTPException(400, "durasi klip tidak dikenal")
    if body.subtitle_lang is not None and body.subtitle_lang.strip().lower() not in SUBTITLE_LANGS:
        raise HTTPException(400, "bahasa terjemahan subtitle tidak dikenal")
    if body.clip_count is not None and not 1 <= body.clip_count <= 10:
        raise HTTPException(400, "Jumlah klip 1 sampai 10")


def _check_local_file(fp: str) -> str:
    try:
        resolved = Path(fp).resolve()
    except OSError as e:
        raise HTTPException(400, f"File tidak bisa diakses: {e}") from None
    if config.WEB:
        uploads = (config.DATA / "uploads").resolve()
        try:
            resolved.relative_to(uploads)
        except ValueError:
            raise HTTPException(403, "Akses path lokal ditolak pada mode Web; gunakan upload file.") from None
    if not resolved.is_file():
        raise HTTPException(400, f"File tidak ditemukan: {fp}")
    return str(resolved)


@router.post("/sessions")
def create_session(body: SessionIn):
    if bool(body.url) == bool(body.file_path):
        raise HTTPException(400, "Isi salah satu: link video atau file lokal")
    if body.url and not body.url.strip().lower().startswith(("http://", "https://")):
        raise HTTPException(400, "Link harus diawali http:// atau https://")
    data = body.model_dump()
    if body.file_path:
        data["file_path"] = _check_local_file(body.file_path)
    _validate_session_opts(body)
    try:
        return pipeline.create_session(data)
    except (ValueError, OSError) as e:
        raise HTTPException(400, str(e)) from None


@router.post("/sessions/batch")
def create_batch_sessions(body: SessionBatchIn):
    urls = [u.strip() for u in body.urls if (u or "").strip()]
    files = [f.strip() for f in body.file_paths if (f or "").strip()]
    if not urls and not files:
        raise HTTPException(400, "Isi minimal 1 link video atau file lokal")
    if len(urls) + len(files) > 20:
        raise HTTPException(400, "Maksimal 20 video per batch")
    for u in urls:
        if not u.lower().startswith(("http://", "https://")):
            raise HTTPException(400, f"Link harus diawali http:// atau https://: {u[:80]}")
    checked_files = [_check_local_file(fp) for fp in files]
    _validate_session_opts(body)
    base_opts = body.model_dump(exclude={"urls", "file_paths"})
    created = []
    try:
        for u in urls:
            created.append(pipeline.create_session({**base_opts, "url": u, "file_path": None}))
        for fp in checked_files:
            created.append(pipeline.create_session({**base_opts, "url": None, "file_path": fp}))
    except (ValueError, OSError) as e:
        raise HTTPException(400, str(e)) from None
    return {"sessions": created, "count": len(created)}


@router.get("/sessions")
def list_sessions(limit: int = 50, offset: int = 0):
    rows = db.all_(
        "SELECT s.*, (SELECT COUNT(*) FROM clips c WHERE c.session_id=s.id AND c.status='done') AS done_count, "
        "(SELECT c.id FROM clips c WHERE c.session_id=s.id AND c.thumb_path IS NOT NULL ORDER BY c.rank LIMIT 1) AS cover_clip "
        "FROM sessions s ORDER BY s.created_at DESC LIMIT ? OFFSET ?", (limit, offset))
    return {"sessions": rows}


@router.get("/sessions/{sid}")
def get_session(sid: str):
    s = db.one("SELECT * FROM sessions WHERE id=?", (sid,))
    if not s:
        raise HTTPException(404, "sesi tidak ada")
    s["clips"] = db.all_("SELECT * FROM clips WHERE session_id=? ORDER BY score_total DESC, rank", (sid,))
    for c in s["clips"]:
        t = db.one("SELECT path FROM crop_tracks WHERE clip_id=?", (c["id"],))
        c["tracking"] = None
        if t:
            a = json.loads(t["path"])
            c["tracking"] = {
                "shots": len(a["shots"]),
                "dual_shots": sum(1 for sh in a["shots"] if len(sh["tracks"]) >= 2),
                "face_shots": sum(1 for sh in a["shots"] if sh["tracks"]),
                "facecam": bool(a.get("facecam")),
            }
    s["result_dir"] = str(pipeline.result_dir(s))
    return s


@router.get("/sessions/{sid}/events")
async def session_events(sid: str, since: int = 0):
    async def gen():
        seq = since
        while True:
            evs = await asyncio.to_thread(pipeline.events_since, sid, seq, 15.0)
            if not evs:
                yield ": ping\n\n"
                continue
            for e in evs:
                seq = e["seq"] + 1
                yield f"data: {json.dumps(e)}\n\n"
    return StreamingResponse(gen(), media_type="text/event-stream", headers={"Cache-Control": "no-cache"})


@router.post("/sessions/{sid}/cancel")
def cancel_session(sid: str):
    pipeline.cancel(sid)
    return {"ok": True}


@router.post("/sessions/{sid}/retry")
def retry_session(sid: str):
    s = db.one("SELECT stage FROM sessions WHERE id=?", (sid,))
    if not s:
        raise HTTPException(404, "sesi tidak ada")
    if s["stage"] not in ("error", "cancelled"):
        raise HTTPException(400, "Sesi ini tidak sedang gagal atau dibatalkan")
    try:
        pipeline.retry(sid)
    except pipeline.SessionBusy as exc:
        raise HTTPException(409, str(exc)) from exc
    return {"ok": True}


@router.get("/active")
def active_session():
    """Sesi yang sedang berjalan (untuk indikator di sidebar)."""
    s = db.one("SELECT id, title, source_url, stage FROM sessions WHERE stage IN "
               "('queued','fetch','transcribe','detect','render') "
               "ORDER BY (stage='queued') ASC, updated_at DESC LIMIT 1")
    if not s:
        return {"session": None, "queued_count": 0}
    cnt = db.one("SELECT COUNT(*) AS n FROM sessions WHERE stage IN ('queued','fetch','transcribe','detect','render')")
    last = next((e for e in reversed(pipeline._events.get(s["id"], [])) if e["kind"] == "progress"), None)
    s["pct"] = last["pct"] if last and last["stage"] == s["stage"] else 0
    s["detail"] = last.get("detail") if last and last["stage"] == s["stage"] else None
    return {"session": s, "queued_count": cnt["n"] if cnt else 1}


@router.post("/sessions/{sid}/render-all")
def render_all(sid: str):
    if not db.one("SELECT id FROM sessions WHERE id=?", (sid,)):
        raise HTTPException(404, "sesi tidak ada")
    try:
        pipeline.render_again(sid)
    except pipeline.SessionBusy as exc:
        raise HTTPException(409, str(exc)) from exc
    return {"ok": True}


@router.delete("/sessions/{sid}")
def delete_session(sid: str):
    if not db.one("SELECT id FROM sessions WHERE id=?", (sid,)):
        raise HTTPException(404, "sesi tidak ada")
    pipeline.cancel(sid)
    pipeline.cleanup_work(sid)
    db.exec_("DELETE FROM sessions WHERE id=?", (sid,))
    return {"ok": True}


@router.get("/sessions/{sid}/source")
def session_source(sid: str):
    s = db.one("SELECT source_path FROM sessions WHERE id=?", (sid,))
    if not s or not s["source_path"] or not Path(s["source_path"]).exists():
        raise HTTPException(404, "video sumber tidak ada")
    return FileResponse(s["source_path"])
