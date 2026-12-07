"""AI Metadata Generator: title, caption, hashtags, description, CTA & thumbnail text."""
from __future__ import annotations

import json
from typing import Any

from autoclipper import ai_analyzer
from autoclipper.ai_provider import AutoClipperAIProvider
import db
from logging_util import get_logger

log = get_logger("aryoclip.autoclipper.metadata")


def _local_metadata_fallback(context_text: str, req_hashtags: list[str], req_mentions: list[str]) -> dict[str, Any]:
    snippet = " ".join((context_text or "").split()[:7]).strip() or "Momen Penting Hari Ini"
    tags = list(dict.fromkeys([*req_hashtags, "#shorts", "#reels", "#fyp", "#aryoclip"]))[:8]
    mention_str = (" " + " ".join(req_mentions)) if req_mentions else ""
    return {
        "title": snippet[:60],
        "caption": f"{snippet} — setuju atau punya pendapat lain?{mention_str} {' '.join(tags[:4])}".strip(),
        "hashtags": tags,
        "description": f"{context_text[:220]}\n\nTonton sampai habis untuk poin lengkapnya.{mention_str}".strip(),
        "cta": "Simpan & bagikan video ini ke temanmu!",
        "thumbnail_text": " ".join(snippet.upper().split()[:4]) or "WAJIB TONTON",
    }


def generate_metadata_for_candidate(
    candidate_id: str,
    language: str = "id",
    ai_client: AutoClipperAIProvider | None = None,
) -> dict[str, Any]:
    cand = db.one(
        """SELECT cc.*, a.session_id, a.summary
           FROM clip_candidates cc
           JOIN ai_analyses a ON a.id = cc.analysis_id
           WHERE cc.id=?""",
        (candidate_id,),
    )
    if not cand:
        raise KeyError("Kandidat klip tidak ditemukan")

    segs = db.all_(
        "SELECT transcript_excerpt, topic, hook_text FROM ai_segments WHERE analysis_id=? AND end_s >= ? AND start_s <= ?",
        (cand["analysis_id"], cand["start_s"], cand["end_s"]),
    )
    context_text = " ".join(
        str(s.get("transcript_excerpt") or s.get("hook_text") or s.get("topic") or "")
        for s in segs
    ).strip() or cand.get("summary") or "Klip video pendek"

    req_hashtags: list[str] = []
    req_mentions: list[str] = []
    if cand.get("campaign_id"):
        rule = db.one("SELECT * FROM campaign_rules WHERE campaign_id=?", (cand["campaign_id"],))
        if rule:
            try:
                req_hashtags = [str(x).strip() for x in json.loads(rule.get("required_hashtags_json") or "[]") if str(x).strip()]
                req_mentions = [str(x).strip() for x in json.loads(rule.get("required_mentions_json") or "[]") if str(x).strip()]
            except json.JSONDecodeError:
                pass

    sys_prompt = (
        f"Buat metadata sosial media dalam {'Bahasa Indonesia' if language == 'id' else 'English'}. "
        "Balas HANYA JSON valid: "
        '{"title":"...","caption":"...","hashtags":["#..."],"description":"...","cta":"...","thumbnail_text":"..."}'
    )
    user_prompt = f"Konteks klip: {context_text[:600]}\nHashtag wajib: {req_hashtags}\nMention wajib: {req_mentions}"

    parsed: dict[str, Any] | None = None
    client = ai_client or AutoClipperAIProvider()
    try:
        res = client.chat(
            sys_prompt,
            user_prompt,
            operation="generate_metadata",
            session_id=cand["session_id"],
            json_mode=True,
        )
        raw = ai_analyzer._extract_json(res.text)
        if isinstance(raw, dict) and raw.get("title"):
            parsed = raw
    except Exception as exc:  # noqa: BLE001
        log.warning("Metadata generator fallback lokal: %s", exc)

    fallback = _local_metadata_fallback(context_text, req_hashtags, req_mentions)
    if parsed is None:
        parsed = fallback

    hashtags = list(dict.fromkeys([
        *req_hashtags,
        *[str(t).strip() for t in (parsed.get("hashtags") or []) if str(t).strip()],
    ]))[:12] or fallback["hashtags"]

    title = str(parsed.get("title") or "").strip()[:100] or fallback["title"]
    caption = str(parsed.get("caption") or "").strip() or fallback["caption"]
    for m in req_mentions:
        if m and m not in caption:
            caption = f"{caption} {m}".strip()
    description = str(parsed.get("description") or "").strip() or fallback["description"]
    cta = str(parsed.get("cta") or "").strip()[:160] or fallback["cta"]
    thumb_text = str(parsed.get("thumbnail_text") or "").strip()[:60] or fallback["thumbnail_text"]

    mid = db.new_id()
    now = db.now()
    db.exec_(
        """INSERT INTO clip_metadata
           (id, clip_id, candidate_id, title, caption, hashtags_json, description, cta, thumbnail_text, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?)""",
        (
            mid,
            cand.get("clip_id"),
            candidate_id,
            title,
            caption,
            json.dumps(hashtags),
            description,
            cta,
            thumb_text,
            now,
            now,
        ),
    )
    row = db.one("SELECT * FROM clip_metadata WHERE id=?", (mid,)) or {}
    row["hashtags"] = hashtags
    return row
