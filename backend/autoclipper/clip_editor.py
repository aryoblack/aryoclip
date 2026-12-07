"""Auto Editor Enhancements: preset clip_templates, face tracking, vertical 9:16 render & thumbnail."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import db
import pipeline
from proc import Job, probe
import render
import styles
from thumbnail import generate_clip_thumbnail
import tracking

BUILTIN_CLIP_TEMPLATES: list[dict[str, Any]] = [
    {
        "id": "ac-tpl-podcast",
        "name": "Podcast Face Track",
        "slug": "podcast-face-track",
        "aspect_ratio": "9:16",
        "config": {
            "format": "face916",
            "face_tracking": 1,
            "subtitle_on": 1,
            "title_overlay": 1,
            "hook_clip_on": 0,
            "auto_zoom": True,
            "resolution": "1080p",
        },
    },
    {
        "id": "ac-tpl-clean",
        "name": "Clean Minimalist Shorts",
        "slug": "clean-minimalist-shorts",
        "aspect_ratio": "9:16",
        "config": {
            "format": "face916",
            "face_tracking": 1,
            "subtitle_on": 1,
            "title_overlay": 0,
            "hook_clip_on": 0,
            "auto_zoom": False,
            "resolution": "1080p",
        },
    },
    {
        "id": "ac-tpl-gaming",
        "name": "Gaming Split 9:16",
        "slug": "gaming-split-916",
        "aspect_ratio": "9:16",
        "config": {
            "format": "gaming916",
            "face_tracking": 1,
            "subtitle_on": 1,
            "title_overlay": 1,
            "hook_clip_on": 0,
            "auto_zoom": False,
            "resolution": "1080p",
        },
    },
    {
        "id": "ac-tpl-blur",
        "name": "Story Blur Background",
        "slug": "story-blur-bg",
        "aspect_ratio": "9:16",
        "config": {
            "format": "blurbg916",
            "face_tracking": 0,
            "subtitle_on": 1,
            "title_overlay": 1,
            "hook_clip_on": 0,
            "auto_zoom": True,
            "resolution": "1080p",
        },
    },
]


def seed_clip_templates() -> None:
    now = db.now()
    conn = db.conn()
    for t in BUILTIN_CLIP_TEMPLATES:
        conn.execute(
            """INSERT INTO clip_templates (id, name, slug, aspect_ratio, preset_config_json, is_builtin, created_at, updated_at)
               VALUES (?,?,?,?,?,1,?,?)
               ON CONFLICT(slug) DO UPDATE SET
                 name=excluded.name, aspect_ratio=excluded.aspect_ratio,
                 preset_config_json=excluded.preset_config_json, updated_at=excluded.updated_at""",
            (t["id"], t["name"], t["slug"], t["aspect_ratio"], json.dumps(t["config"]), now, now),
        )
    conn.commit()


def list_clip_templates() -> list[dict[str, Any]]:
    seed_clip_templates()
    rows = db.all_("SELECT * FROM clip_templates ORDER BY is_builtin DESC, name ASC")
    for r in rows:
        try:
            r["config"] = json.loads(r.get("preset_config_json") or "{}")
        except json.JSONDecodeError:
            r["config"] = {}
    return rows


def apply_template_to_clip(clip_id: str, template_id: str) -> dict[str, Any]:
    seed_clip_templates()
    tpl = db.one("SELECT * FROM clip_templates WHERE id=? OR slug=?", (template_id, template_id))
    if not tpl:
        raise KeyError("Template tidak ditemukan")
    clip = db.one("SELECT * FROM clips WHERE id=?", (clip_id,))
    if not clip:
        raise KeyError("Klip tidak ditemukan")
    cfg = json.loads(tpl.get("preset_config_json") or "{}")
    fields: dict[str, Any] = {}
    for k in ("format", "face_tracking", "subtitle_on", "title_overlay", "hook_clip_on", "resolution"):
        if k in cfg:
            fields[k] = cfg[k]
    if fields:
        db.update("clips", clip_id, fields)
    return db.one("SELECT * FROM clips WHERE id=?", (clip_id,)) or {}


def auto_edit_clip(
    clip_id: str,
    template_id: str | None = None,
    generate_thumb: bool = True,
    thumb_text: str | None = None,
) -> dict[str, Any]:
    """Jalankan auto-edit klip menggunakan FFmpeg & tracking pipeline existing."""
    if template_id:
        apply_template_to_clip(clip_id, template_id)

    clip = db.one("SELECT * FROM clips WHERE id=?", (clip_id,))
    if not clip:
        raise KeyError("Klip tidak ditemukan")
    sess = db.one("SELECT * FROM sessions WHERE id=?", (clip["session_id"],))
    if not sess:
        raise KeyError("Sesi klip tidak ditemukan")

    src = Path(sess.get("source_path") or "")
    if not src.is_file():
        raise FileNotFoundError(f"Video sumber tidak ditemukan: {src}")

    tr = db.one("SELECT * FROM transcripts WHERE session_id=?", (sess["id"],))
    words = json.loads(tr.get("words") or "[]") if tr else []
    info = probe(src)
    src_w, src_h, src_dur = info["width"], info["height"], info["duration"]

    out_dir = Path(sess.get("output_dir") or pipeline.output_root())
    out_dir.mkdir(parents=True, exist_ok=True)
    work = pipeline.work_dir(sess["id"], out_dir)
    work.mkdir(parents=True, exist_ok=True)

    job = Job()
    analysis = None
    if clip.get("format") in ("face916", "gaming916") and clip.get("face_tracking", 1):
        analysis = tracking.analyze(
            src,
            float(clip["start_s"]),
            float(clip["end_s"]),
            src_w,
            src_h,
            job,
            auto=True,
        )

    style = styles.get(clip.get("caption_style_id") or styles.DEFAULT_ID) or styles.get(styles.DEFAULT_ID)
    out_path = out_dir / f"ac_clip_{clip['rank']:02d}_{clip_id[:6]}.mp4"

    db.update("clips", clip_id, {"status": "rendering", "error": None})
    try:
        render.render_clip(
            src, src_w, src_h, clip, words, out_path, work, job,
            style, analysis, watermark=None, source_dur=src_dur,
        )
        thumb_path_str = clip.get("thumb_path") or ""
        if generate_thumb and out_path.is_file():
            meta = db.one("SELECT thumbnail_text FROM clip_metadata WHERE clip_id=? ORDER BY created_at DESC LIMIT 1", (clip_id,))
            txt = thumb_text if thumb_text is not None else ((meta.get("thumbnail_text") if meta else "") or clip.get("hook_title") or "")
            aspect = "9:16" if clip.get("format") in ("face916", "blurbg916", "gaming916") else "16:9"
            thumb_out = out_dir / f"ac_thumb_{clip['rank']:02d}_{clip_id[:6]}.jpg"
            dur = max(0.5, float(clip["end_s"]) - float(clip["start_s"]))
            generate_clip_thumbnail(out_path, thumb_out, timestamp_s=min(1.5, dur / 2.0), text=txt, aspect=aspect)
            thumb_path_str = str(thumb_out)

        db.update("clips", clip_id, {"status": "done", "output_path": str(out_path), "thumb_path": thumb_path_str})
    except Exception as exc:
        db.update("clips", clip_id, {"status": "failed", "error": str(exc)[:300]})
        raise

    return db.one("SELECT * FROM clips WHERE id=?", (clip_id,)) or {}
