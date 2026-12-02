from __future__ import annotations

from fastapi import APIRouter

import db

router = APIRouter()

ACTIVE_SESSION_STAGES = ("queued", "fetch", "transcribe", "detect", "render")


@router.get("/dashboard")
def get_dashboard():
    conn = db.conn()
    total_projects = conn.execute("SELECT COUNT(*) FROM sessions").fetchone()[0]
    total_clips = conn.execute("SELECT COUNT(*) FROM clips").fetchone()[0]
    total_exports = conn.execute(
        "SELECT COUNT(*) FROM export_jobs WHERE status = 'done'"
    ).fetchone()[0]
    active_sessions = conn.execute(
        f"SELECT COUNT(*) FROM sessions WHERE stage IN ({','.join('?' for _ in ACTIVE_SESSION_STAGES)})",
        ACTIVE_SESSION_STAGES,
    ).fetchone()[0]
    active_exports = conn.execute(
        "SELECT COUNT(*) FROM export_jobs WHERE status IN ('queued', 'running')"
    ).fetchone()[0]

    recent_projects = [
        dict(r)
        for r in conn.execute(
            """SELECT s.id, s.title, s.source_type, s.stage AS status,
                      s.duration_s AS duration, s.created_at,
                      (SELECT COUNT(*) FROM clips c WHERE c.session_id = s.id) AS clip_count
               FROM sessions s
               ORDER BY s.created_at DESC
               LIMIT 6"""
        ).fetchall()
    ]

    recent_exports = [
        dict(r)
        for r in conn.execute(
            """SELECT j.id, r.clip_id, c.session_id, j.format, j.resolution, j.status,
                      j.output AS output_path, c.hook_title AS clip_title, s.title AS session_title
               FROM export_jobs j
               JOIN export_revisions r ON r.id = j.revision
               LEFT JOIN clips c ON c.id = r.clip_id
               LEFT JOIN sessions s ON s.id = c.session_id
               ORDER BY j.rowid DESC
               LIMIT 6"""
        ).fetchall()
    ]

    return {
        "stats": {
            "total_projects": total_projects,
            "total_clips": total_clips,
            "total_exports": total_exports,
            "active_jobs": active_sessions + active_exports,
        },
        "recent_projects": recent_projects,
        "recent_exports": recent_exports,
    }


@router.get("/queue")
def get_queue():
    conn = db.conn()
    sessions = [
        dict(r)
        for r in conn.execute(
            """SELECT id, title, source_type, stage AS status,
                      error, created_at
               FROM sessions
               ORDER BY
                 CASE WHEN stage IN ('queued','fetch','transcribe','detect','render') THEN 0 ELSE 1 END,
                 created_at DESC
               LIMIT 25"""
        ).fetchall()
    ]
    exports = [
        dict(r)
        for r in conn.execute(
            """SELECT j.id, c.session_id, r.clip_id, j.format, j.resolution, j.status,
                      j.error, c.hook_title AS clip_title
               FROM export_jobs j
               JOIN export_revisions r ON r.id = j.revision
               LEFT JOIN clips c ON c.id = r.clip_id
               ORDER BY
                 CASE WHEN j.status IN ('queued','running') THEN 0 ELSE 1 END,
                 j.rowid DESC
               LIMIT 25"""
        ).fetchall()
    ]
    return {"sessions": sessions, "exports": exports}


from fastapi import HTTPException
from pydantic import BaseModel


class SessionRenameIn(BaseModel):
    title: str


@router.get("/presets/social")
def get_social_presets():
    from render import SOCIAL_PRESETS
    return {"presets": [{"id": k, **v} for k, v in SOCIAL_PRESETS.items()]}


@router.patch("/sessions/{sid}")
def rename_session(sid: str, body: SessionRenameIn):
    title = body.title.strip()
    if not title:
        raise HTTPException(400, "Judul proyek tidak boleh kosong")
    row = db.one("SELECT id FROM sessions WHERE id=?", (sid,))
    if not row:
        raise HTTPException(404, "Proyek tidak ditemukan")
    db.conn().execute(
        "UPDATE sessions SET title=?, updated_at=? WHERE id=?",
        (title[:160], db.now(), sid),
    )
    db.conn().commit()
    return {"id": sid, "title": title[:160]}


@router.get("/sessions/{sid}/exports")
def list_session_exports(sid: str):
    row = db.one("SELECT id FROM sessions WHERE id=?", (sid,))
    if not row:
        raise HTTPException(404, "Proyek tidak ditemukan")
    rows = [
        dict(r)
        for r in db.conn().execute(
            """SELECT j.id, r.clip_id, c.hook_title AS clip_title, j.format, j.resolution,
                      j.status, j.output, j.error
               FROM export_jobs j
               JOIN export_revisions r ON r.id = j.revision
               JOIN clips c ON c.id = r.clip_id
               WHERE c.session_id = ?
               ORDER BY j.rowid DESC""",
            (sid,),
        ).fetchall()
    ]
    return {"session_id": sid, "exports": rows}
