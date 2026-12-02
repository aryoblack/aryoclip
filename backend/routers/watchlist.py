"""Channel Watchlist & Auto-Clipper router untuk AryoClip.

Memantau daftar channel YouTube (pribadi atau Creative Commons) dan otomatis
mengirim video baru yang memenuhi durasi minimal ke antrian clipping.
"""
from __future__ import annotations

import json
from typing import Any
from urllib.parse import urlparse

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field

import db

router = APIRouter(tags=["Channel Watchlist"])


def _load_watchlists() -> list[dict[str, Any]]:
    row = db.one("SELECT value FROM settings WHERE key='channel_watchlists'")
    if not row:
        return []
    try:
        items = json.loads(row["value"] or "[]")
        return [x for x in items if isinstance(x, dict) and x.get("id") and x.get("channel_url")]
    except json.JSONDecodeError:
        return []


def _save_watchlists(items: list[dict[str, Any]]) -> None:
    conn = db.conn()
    conn.execute(
        """INSERT INTO settings (key, value, updated_at) VALUES ('channel_watchlists', ?, ?)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at""",
        (json.dumps(items, ensure_ascii=False), db.now()),
    )
    conn.commit()


def _extract_channel_recent(channel_url: str, max_items: int = 5) -> list[dict[str, Any]]:
    import yt_dlp  # noqa: PLC0415

    opts = {
        "extract_flat": True,
        "quiet": True,
        "no_warnings": True,
        "skip_download": True,
        "ignoreerrors": True,
        "playlistend": max_items,
    }
    target = channel_url.rstrip("/")
    if not target.endswith(("/videos", "/streams")):
        target = f"{target}/videos"
    with yt_dlp.YoutubeDL(opts) as ydl:
        info = ydl.extract_info(target, download=False)
    return list((info or {}).get("entries") or [])


@router.get("/watchlist")
def list_watchlists():
    return {"channels": _load_watchlists()}


class WatchlistIn(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)
    channel_url: str = Field(..., min_length=10, max_length=300)
    min_duration_s: int = Field(default=300, ge=0, le=14400)
    auto_queue: bool = True


@router.post("/watchlist")
def add_watchlist(body: WatchlistIn):
    url = body.channel_url.strip()
    parsed = urlparse(url)
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise HTTPException(400, "URL channel harus diawali http:// atau https://")
    items = _load_watchlists()
    if any(x["channel_url"].rstrip("/") == url.rstrip("/") for x in items):
        raise HTTPException(409, "Channel sudah ada di watchlist")
    entry = {
        "id": db.new_id(),
        "name": body.name.strip(),
        "channel_url": url,
        "min_duration_s": int(body.min_duration_s),
        "auto_queue": bool(body.auto_queue),
        "last_checked_at": None,
        "seen_ids": [],
    }
    items.append(entry)
    _save_watchlists(items)
    return {"channel": entry}


@router.delete("/watchlist/{wid}")
def delete_watchlist(wid: str):
    items = _load_watchlists()
    kept = [x for x in items if x["id"] != wid]
    if len(kept) == len(items):
        raise HTTPException(404, "Channel watchlist tidak ditemukan")
    _save_watchlists(kept)
    return {"ok": True, "id": wid}


@router.post("/watchlist/check")
def check_watchlists(wid: str | None = None):
    from routers.sessions import SessionBatchIn, create_batch_sessions  # noqa: PLC0415

    items = _load_watchlists()
    if not items:
        return {"checked": 0, "queued_urls": [], "queued_sessions": []}

    st = db.get_settings()
    queued_urls: list[str] = []
    checked = 0

    for ch in items:
        if wid and ch["id"] != wid:
            continue
        checked += 1
        seen = set(ch.get("seen_ids") or [])
        min_dur = int(ch.get("min_duration_s") or 0)
        try:
            entries = _extract_channel_recent(ch["channel_url"], max_items=5)
        except Exception:  # noqa: BLE001
            continue
        for ent in entries:
            if not isinstance(ent, dict):
                continue
            vid = str(ent.get("id") or "").strip()
            if not vid or vid in seen:
                continue
            dur = float(ent.get("duration") or 0)
            if min_dur > 0 and dur > 0 and dur < min_dur:
                continue
            url = str(ent.get("webpage_url") or ent.get("url") or f"https://www.youtube.com/watch?v={vid}").strip()
            if not url.startswith("http"):
                url = f"https://www.youtube.com/watch?v={vid}"
            seen.add(vid)
            if ch.get("auto_queue", True):
                queued_urls.append(url)
        ch["seen_ids"] = list(seen)[-100:]
        ch["last_checked_at"] = db.now()

    _save_watchlists(items)

    queued_sessions: list[str] = []
    if queued_urls:
        batch = SessionBatchIn(
            urls=queued_urls[:20],
            provider=st.get("provider") or "groq",
            model=st.get("model") or "llama-3.3-70b-versatile",
            transcribe_mode=st.get("transcribe_mode") or "offline",
            clip_count=int(st.get("clip_count") or 5),
            clip_duration=str(st.get("clip_duration") or "30-60"),
            resolution=str(st.get("resolution") or "1080p"),
        )
        res = create_batch_sessions(batch)
        queued_sessions = res.get("session_ids") or [s["id"] for s in (res.get("sessions") or [])]

    return {"checked": checked, "queued_urls": queued_urls, "queued_sessions": queued_sessions}
