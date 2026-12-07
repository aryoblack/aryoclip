"""Dynamic Subtitle & Word-Highlighting module untuk AI Auto Clipper (re-use captions.py & styles.py)."""
from __future__ import annotations

import json
from typing import Any

import captions
import db
from render import clip_segments, out_size
import styles


def list_subtitle_presets() -> list[dict[str, Any]]:
    styles.seed()
    return styles.all_()


def build_clip_subtitle_ass(
    clip_id: str,
    style_id: str | None = None,
    highlight_keywords: list[str] | None = None,
) -> dict[str, Any]:
    """Bangun konten ASS & SRT dinamis dengan word-highlighting untuk klip tertentu."""
    clip = db.one("SELECT * FROM clips WHERE id=?", (clip_id,))
    if not clip:
        raise KeyError("Klip tidak ditemukan")
    sess = db.one("SELECT * FROM sessions WHERE id=?", (clip["session_id"],))
    tr = db.one("SELECT * FROM transcripts WHERE session_id=?", (clip["session_id"],))
    words = json.loads(tr.get("words") or "[]") if tr else []

    styles.seed()
    chosen_id = style_id or clip.get("caption_style_id") or styles.DEFAULT_ID
    style = dict(styles.get(chosen_id) or styles.get(styles.DEFAULT_ID) or captions.DEFAULT_STYLE)

    src_dur = float((sess or {}).get("duration_s") or clip["end_s"])
    segs = clip_segments(clip, src_dur)
    overrides = json.loads(clip.get("caption_overrides") or "{}")
    c_start = float(clip["start_s"])
    c_end = float(clip["end_s"])

    w, h = out_size(clip.get("format") or "face916", clip.get("resolution") or "1080p")
    ass_text = captions.build_ass(
        words,
        c_start,
        c_end,
        w,
        h,
        style=style,
        overrides=overrides,
        title=clip.get("hook_title") if clip.get("title_overlay") else None,
        segments=segs,
        highlight_keywords=highlight_keywords or None,
    )
    srt_text = captions.build_srt(
        words,
        c_start,
        c_end,
        style=style,
        overrides=overrides,
        segments=segs,
        highlight_keywords=highlight_keywords or None,
    )
    in_range = [wd for wd in words if float(wd.get("e") or 0) >= c_start and float(wd.get("s") or 0) <= c_end]
    return {
        "clip_id": clip_id,
        "style_id": chosen_id,
        "word_count": len(in_range),
        "ass": ass_text,
        "srt": srt_text,
    }
