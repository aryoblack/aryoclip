"""Viral Radar / Trending Discovery router untuk AryoClip.

Mendukung niche bawaan maupun niche kustom buatan pengguna, serta filter
video Creative Commons (CC BY / boleh di-clipping) melalui yt-dlp.
"""
from __future__ import annotations

import json
import math
import re
import time
from typing import Any
from urllib.parse import urlencode

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field

import db

router = APIRouter(tags=["Viral Discovery"])

VIRAL_NICHES: dict[str, dict[str, str]] = {
    "trending_id": {"label": "Trending Indonesia", "query": f"viral trending indonesia terbaru {time.localtime().tm_year}"},
    "podcast": {"label": "Podcast & Talkshow", "query": "podcast indonesia viral full episode"},
    "tech_ai": {"label": "AI & Teknologi", "query": "ai technology tutorial news explained"},
    "gaming": {"label": "Gaming Highlights", "query": "gaming stream highlights funny moments"},
    "finance": {"label": "Bisnis & Keuangan", "query": "bisnis keuangan investasi podcast indonesia"},
    "education": {"label": "Edukasi & Fakta", "query": "edukasi sains fakta menarik penjelasan"},
    "entertainment": {"label": "Hiburan & Kreator", "query": "hiburan kreator youtube viral indonesia"},
}

_CACHE_TTL_S = 300.0
_CACHE: dict[tuple[str, int, int, bool], tuple[float, list[dict[str, Any]]]] = {}


def _load_custom_niches() -> list[dict[str, str]]:
    row = db.one("SELECT value FROM settings WHERE key='custom_niches'")
    if not row:
        return []
    try:
        items = json.loads(row["value"] or "[]")
        return [x for x in items if isinstance(x, dict) and x.get("id") and x.get("label") and x.get("query")]
    except json.JSONDecodeError:
        return []


def _save_custom_niches(items: list[dict[str, str]]) -> None:
    conn = db.conn()
    conn.execute(
        """INSERT INTO settings (key, value, updated_at) VALUES ('custom_niches', ?, ?)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at""",
        (json.dumps(items, ensure_ascii=False), db.now()),
    )
    conn.commit()


def _all_niches_map() -> dict[str, dict[str, Any]]:
    out: dict[str, dict[str, Any]] = {
        k: {"id": k, **v, "builtin": True} for k, v in VIRAL_NICHES.items()
    }
    for item in _load_custom_niches():
        out[item["id"]] = {"id": item["id"], "label": item["label"], "query": item["query"], "builtin": False}
    return out


def _score_candidate(item: dict[str, Any]) -> tuple[int, str]:
    views = int(item.get("view_count") or 0)
    dur = float(item.get("duration") or 0)
    view_score = min(75.0, math.log10(max(10, views)) * 11.0) if views > 0 else 28.0
    if 300 <= dur <= 3600:
        dur_score = 25.0
        dur_note = "Durasi ideal untuk banyak klip"
    elif 180 <= dur < 300:
        dur_score = 18.0
        dur_note = "Durasi cukup untuk 2-4 klip"
    elif dur > 3600:
        dur_score = 20.0
        dur_note = "Video panjang (podcast/stream)"
    else:
        dur_score = 8.0
        dur_note = "Video pendek"
    score = max(10, min(99, round(view_score + dur_score)))
    reason = f"{views:,} views · {dur_note}" if views > 0 else dur_note
    return score, reason


def _extract_yt_search(query: str, fetch_count: int, clippable_only: bool = False) -> list[dict[str, Any]]:
    import yt_dlp  # noqa: PLC0415

    opts = {
        "extract_flat": True,
        "quiet": True,
        "no_warnings": True,
        "skip_download": True,
        "ignoreerrors": True,
        "playlistend": fetch_count,
    }
    if clippable_only:
        # YouTube filter sp=EgIwAQ== membatasi hasil hanya video berlisensi Creative Commons (CC BY)
        target = "https://www.youtube.com/results?" + urlencode({"search_query": query, "sp": "EgIwAQ=="})
    else:
        target = f"ytsearch{fetch_count}:{query}"

    with yt_dlp.YoutubeDL(opts) as ydl:
        info = ydl.extract_info(target, download=False)
    return list((info or {}).get("entries") or [])


def discover_viral_videos(
    query: str,
    limit: int = 12,
    min_duration_s: int = 180,
    clippable_only: bool = True,
    refresh: bool = False,
) -> list[dict[str, Any]]:
    q = (query or "").strip()
    if not q:
        raise ValueError("Kata kunci pencarian tidak boleh kosong")
    limit = max(1, min(24, int(limit)))
    min_dur = max(0, int(min_duration_s))
    cache_key = (q.lower(), limit, min_dur, bool(clippable_only))
    now = time.time()
    if not refresh and cache_key in _CACHE:
        ts, cached = _CACHE[cache_key]
        if now - ts < _CACHE_TTL_S:
            return cached

    raw_entries = _extract_yt_search(q, min(30, limit * 2), clippable_only=clippable_only)
    results: list[dict[str, Any]] = []
    seen_urls: set[str] = set()
    for entry in raw_entries:
        if not isinstance(entry, dict):
            continue
        vid = str(entry.get("id") or "").strip()
        url = str(entry.get("webpage_url") or entry.get("url") or "").strip()
        if not url and vid:
            url = f"https://www.youtube.com/watch?v={vid}"
        elif url and not url.startswith("http") and vid:
            url = f"https://www.youtube.com/watch?v={vid}"
        if not url or url in seen_urls:
            continue
        if "/watch?" not in url and "youtu.be/" not in url and not vid:
            continue
        dur = float(entry.get("duration") or 0)
        if min_dur > 0 and dur > 0 and dur < min_dur:
            continue
        seen_urls.add(url)
        score, reason = _score_candidate(entry)
        thumbs = entry.get("thumbnails") or []
        thumb = entry.get("thumbnail") or (thumbs[-1].get("url") if thumbs and isinstance(thumbs[-1], dict) else "")
        if not thumb and vid:
            thumb = f"https://i.ytimg.com/vi/{vid}/hqdefault.jpg"
        results.append(
            {
                "id": vid or url,
                "title": (entry.get("title") or "Video tanpa judul").strip(),
                "url": url,
                "channel": (entry.get("channel") or entry.get("uploader") or "Kreator").strip(),
                "duration_s": round(dur) if dur else 0,
                "view_count": int(entry.get("view_count") or 0),
                "thumbnail": thumb,
                "upload_date": entry.get("upload_date") or "",
                "viral_score": score,
                "reason": reason,
                "clippable": bool(clippable_only),
                "license_note": "Creative Commons (CC BY) · Boleh di-clipping dengan atribusi" if clippable_only else "",
            }
        )

    results.sort(key=lambda x: (x["viral_score"], x["view_count"]), reverse=True)
    trimmed = results[:limit]
    _CACHE[cache_key] = (now, trimmed)
    return trimmed


@router.get("/discovery/niches")
def get_discovery_niches():
    return {"niches": list(_all_niches_map().values())}


class CustomNicheIn(BaseModel):
    label: str = Field(..., min_length=2, max_length=40)
    query: str = Field(..., min_length=2, max_length=120)


@router.post("/discovery/niches")
def add_custom_niche(body: CustomNicheIn):
    label = body.label.strip()
    query = body.query.strip()
    if not label or not query:
        raise HTTPException(400, "Nama niche dan kata kunci wajib diisi")
    slug = re.sub(r"[^a-z0-9]+", "_", label.lower()).strip("_") or "niche"
    nid = f"custom_{slug}"
    items = _load_custom_niches()
    existing_ids = {x["id"] for x in items} | set(VIRAL_NICHES.keys())
    if nid in existing_ids:
        nid = f"{nid}_{int(time.time()) % 10000}"
    entry = {"id": nid, "label": label, "query": query}
    items.append(entry)
    _save_custom_niches(items)
    return {"niche": {**entry, "builtin": False}}


@router.delete("/discovery/niches/{nid}")
def delete_custom_niche(nid: str):
    if nid in VIRAL_NICHES:
        raise HTTPException(400, "Niche bawaan tidak dapat dihapus")
    items = _load_custom_niches()
    kept = [x for x in items if x["id"] != nid]
    if len(kept) == len(items):
        raise HTTPException(404, "Niche kustom tidak ditemukan")
    _save_custom_niches(kept)
    return {"ok": True, "id": nid}


@router.get("/discovery/trending")
def get_trending(
    niche: str = "trending_id",
    q: str = "",
    limit: int = 12,
    min_dur: int = 180,
    clippable_only: int = 1,
    refresh: int = 0,
):
    niches = _all_niches_map()
    query = q.strip() or niches.get(niche, niches["trending_id"])["query"]
    try:
        items = discover_viral_videos(
            query,
            limit=limit,
            min_duration_s=min_dur,
            clippable_only=bool(clippable_only),
            refresh=bool(refresh),
        )
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(502, f"Gagal mengambil daftar video viral: {exc}") from None
    return {"niche": niche, "query": query, "clippable_only": bool(clippable_only), "items": items}


class DiscoveryQueueIn(BaseModel):
    urls: list[str] = Field(..., min_length=1, max_length=20)
    format: str = "face916"
    resolution: str = "1080p"
    clip_count: int = 5
    clip_duration: str = "30-60"
    subtitle_on: bool = True
    hook_clip_on: bool = False


@router.post("/discovery/queue")
def queue_discovered_videos(body: DiscoveryQueueIn):
    from routers.sessions import SessionBatchIn, create_batch_sessions  # noqa: PLC0415

    urls = [u.strip() for u in body.urls if u and u.strip()]
    if not urls:
        raise HTTPException(400, "Pilih minimal satu video untuk diproses")
    st = db.get_settings()
    batch = SessionBatchIn(
        urls=urls,
        provider=st.get("provider") or "groq",
        model=st.get("model") or "llama-3.3-70b-versatile",
        transcribe_mode=st.get("transcribe_mode") or "offline",
        clip_count=body.clip_count,
        clip_duration=body.clip_duration,
        format=body.format,
        resolution=body.resolution,
        subtitle_on=body.subtitle_on,
        hook_clip_on=body.hook_clip_on,
    )
    return create_batch_sessions(batch)
