"""AI Analyzer: segmentasi timestamp, ekstraksi topik, deteksi hook & storytelling arc."""
from __future__ import annotations

import json
from typing import Any

from autoclipper.ai_provider import AutoClipperAIProvider
from config import PROVIDERS
import db
from logging_util import get_logger

log = get_logger("aryoclip.autoclipper.analyzer")

_VALID_ROLES = {"hook", "setup", "climax", "resolution", "body"}


def _extract_json(raw: str) -> Any:
    txt = (raw or "").strip()
    if txt.startswith("```"):
        lines = txt.splitlines()
        txt = "\n".join(lines[1:-1] if lines and lines[-1].strip().startswith("```") else lines[1:]).strip()
    return json.loads(txt)


def _group_transcript_blocks(segments: list[dict[str, Any]], words: list[dict[str, Any]], max_blocks: int = 24) -> list[dict[str, Any]]:
    """Normalisasi transkrip menjadi blok ber-timestamp untuk analisis."""
    blocks: list[dict[str, Any]] = []
    if segments:
        for seg in segments:
            txt = str(seg.get("text") or "").strip()
            if not txt:
                continue
            s = float(seg.get("s") or 0.0)
            e = float(seg.get("e") or (s + 4.0))
            blocks.append({"s": round(s, 2), "e": round(max(s + 0.5, e), 2), "text": txt})
    elif words:
        cur_words: list[str] = []
        cur_s: float | None = None
        cur_e = 0.0
        for w in words:
            t = str(w.get("t") or "").strip()
            if not t:
                continue
            ws = float(w.get("s") or 0.0)
            we = float(w.get("e") or ws + 0.3)
            if cur_s is None:
                cur_s = ws
            cur_words.append(t)
            cur_e = we
            if len(cur_words) >= 18 or t.endswith((".", "!", "?")):
                blocks.append({"s": round(cur_s, 2), "e": round(max(cur_s + 0.5, cur_e), 2), "text": " ".join(cur_words)})
                cur_words = []
                cur_s = None
        if cur_words and cur_s is not None:
            blocks.append({"s": round(cur_s, 2), "e": round(max(cur_s + 0.5, cur_e), 2), "text": " ".join(cur_words)})

    if len(blocks) <= max_blocks:
        return blocks

    # Gabungkan blok berdekatan jika terlalu banyak agar muat konteks LLM
    step = (len(blocks) + max_blocks - 1) // max_blocks
    merged: list[dict[str, Any]] = []
    for i in range(0, len(blocks), step):
        chunk = blocks[i:i + step]
        merged.append({
            "s": chunk[0]["s"],
            "e": chunk[-1]["e"],
            "text": " ".join(x["text"] for x in chunk),
        })
    return merged


def _local_fallback_analysis(blocks: list[dict[str, Any]]) -> dict[str, Any]:
    """Analisis deterministik lokal bila AI cloud tidak tersedia."""
    if not blocks:
        return {"summary": "Transkrip kosong.", "topics": [], "segments": []}
    segs = []
    n = len(blocks)
    for idx, b in enumerate(blocks):
        txt = b["text"]
        role = "hook" if idx == 0 else ("climax" if idx == n // 2 else ("resolution" if idx == n - 1 else "body"))
        score = 82.0 if role in ("hook", "climax") else 68.0
        if "?" in txt or "!" in txt:
            score = min(95.0, score + 8.0)
        segs.append({
            "start_s": b["s"],
            "end_s": b["e"],
            "topic": " ".join(txt.split()[:4]),
            "hook_text": txt[:120],
            "storytelling_role": role,
            "context_note": "Analisis lokal berbasis struktur transkrip.",
            "transcript_excerpt": txt[:240],
            "interesting_score": score,
        })
    return {
        "summary": " ".join(b["text"] for b in blocks[:2])[:260],
        "topics": list(dict.fromkeys(s["topic"] for s in segs if s["topic"]))[:5],
        "segments": segs,
    }


def analyze_session(
    session_id: str,
    campaign_id: str | None = None,
    provider_id: str | None = None,
    model: str | None = None,
    ai_client: AutoClipperAIProvider | None = None,
) -> dict[str, Any]:
    """Analisis transkrip sesi dan simpan ke ai_analyses + ai_segments."""
    sess = db.one("SELECT * FROM sessions WHERE id=?", (session_id,))
    if not sess:
        raise KeyError("Sesi tidak ditemukan")
    tr = db.one("SELECT * FROM transcripts WHERE session_id=?", (session_id,))
    if not tr:
        raise ValueError("Transkrip sesi belum tersedia")

    words = json.loads(tr.get("words") or "[]")
    segments = json.loads(tr.get("segments") or "[]")
    blocks = _group_transcript_blocks(segments, words)
    if not blocks:
        raise ValueError("Transkrip sesi kosong")

    st = db.get_settings()
    pid = (provider_id or sess.get("provider") or st.get("provider") or "groq").strip()
    default_mdl = PROVIDERS.get(pid, {}).get("models", ["openai/gpt-oss-120b"])[0]
    mdl = (model or sess.get("model") or st.get("model") or default_mdl).strip()

    numbered = "\n".join(f"[{b['s']:.2f}-{b['e']:.2f}] {b['text']}" for b in blocks)
    sys_prompt = (
        "Kamu adalah analis konten video profesional. Analisis transkrip ber-timestamp berikut dan balas HANYA JSON valid:\n"
        '{"summary":"...","topics":["..."],"segments":[{"start_s":0.0,"end_s":10.0,"topic":"...",'
        '"hook_text":"...","storytelling_role":"hook|setup|climax|resolution|body",'
        '"context_note":"...","transcript_excerpt":"...","interesting_score":0-100}]}'
    )
    user_prompt = f"Judul video: {sess.get('title') or '-'}\nTranskrip:\n{numbered}"

    parsed: dict[str, Any] | None = None
    client = ai_client or AutoClipperAIProvider()
    try:
        res = client.chat(
            sys_prompt,
            user_prompt,
            operation="analyze_transcript",
            provider_id=pid,
            model=mdl,
            session_id=session_id,
            json_mode=True,
        )
        data = _extract_json(res.text)
        if isinstance(data, dict) and isinstance(data.get("segments"), list) and data["segments"]:
            parsed = data
    except Exception as exc:  # noqa: BLE001
        log.warning("AI Analyzer fallback lokal untuk sesi %s: %s", session_id, exc)

    if parsed is None:
        parsed = _local_fallback_analysis(blocks)
        pid_saved, mdl_saved = "local", "heuristic"
    else:
        pid_saved, mdl_saved = pid, mdl

    aid = db.new_id()
    now = db.now()
    topics = [str(t).strip() for t in (parsed.get("topics") or []) if str(t).strip()][:12]
    summary = str(parsed.get("summary") or "").strip()

    conn = db.conn()
    conn.execute(
        """INSERT INTO ai_analyses (id, session_id, campaign_id, provider, model, summary, topics_json, status, created_at)
           VALUES (?,?,?,?,?,?,?,'completed',?)""",
        (aid, session_id, campaign_id, pid_saved, mdl_saved, summary, json.dumps(topics), now),
    )

    saved_segs: list[dict[str, Any]] = []
    for raw_s in parsed.get("segments") or []:
        if not isinstance(raw_s, dict):
            continue
        s_val = max(0.0, float(raw_s.get("start_s") or 0.0))
        e_val = max(s_val + 0.5, float(raw_s.get("end_s") or (s_val + 5.0)))
        role = str(raw_s.get("storytelling_role") or "body").lower()
        if role not in _VALID_ROLES:
            role = "body"
        score = max(0.0, min(100.0, float(raw_s.get("interesting_score") or 50.0)))
        sid = db.new_id()
        seg_row = {
            "id": sid,
            "analysis_id": aid,
            "start_s": round(s_val, 2),
            "end_s": round(e_val, 2),
            "topic": str(raw_s.get("topic") or "").strip()[:120],
            "hook_text": str(raw_s.get("hook_text") or "").strip()[:240],
            "storytelling_role": role,
            "context_note": str(raw_s.get("context_note") or "").strip()[:300],
            "transcript_excerpt": str(raw_s.get("transcript_excerpt") or "").strip()[:400],
            "interesting_score": round(score, 1),
        }
        conn.execute(
            """INSERT INTO ai_segments
               (id, analysis_id, start_s, end_s, topic, hook_text, storytelling_role,
                context_note, transcript_excerpt, interesting_score)
               VALUES (?,?,?,?,?,?,?,?,?,?)""",
            (
                seg_row["id"], aid, seg_row["start_s"], seg_row["end_s"],
                seg_row["topic"], seg_row["hook_text"], seg_row["storytelling_role"],
                seg_row["context_note"], seg_row["transcript_excerpt"], seg_row["interesting_score"],
            ),
        )
        saved_segs.append(seg_row)
    conn.commit()
    return get_analysis(aid) or {}


def get_analysis(analysis_id: str) -> dict[str, Any] | None:
    row = db.one("SELECT * FROM ai_analyses WHERE id=?", (analysis_id,))
    if not row:
        return None
    try:
        row["topics"] = json.loads(row.get("topics_json") or "[]")
    except json.JSONDecodeError:
        row["topics"] = []
    row["segments"] = db.all_(
        "SELECT * FROM ai_segments WHERE analysis_id=? ORDER BY start_s ASC",
        (analysis_id,),
    )
    return row


def list_session_analyses(session_id: str) -> list[dict[str, Any]]:
    rows = db.all_(
        "SELECT * FROM ai_analyses WHERE session_id=? ORDER BY created_at DESC",
        (session_id,),
    )
    for r in rows:
        try:
            r["topics"] = json.loads(r.get("topics_json") or "[]")
        except json.JSONDecodeError:
            r["topics"] = []
    return rows
