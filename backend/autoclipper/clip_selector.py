"""AI Clip Selector: deteksi batas start/end, scoring multi-dimensi, anti-duplikat & ranking."""
from __future__ import annotations

import json
from typing import Any

from autoclipper import ai_analyzer
from autoclipper.ai_provider import AutoClipperAIProvider
import db
from logging_util import get_logger

log = get_logger("aryoclip.autoclipper.selector")


def _overlap_ratio(a_s: float, a_e: float, b_s: float, b_e: float) -> float:
    inter = max(0.0, min(a_e, b_e) - max(a_s, b_s))
    if inter <= 0.0:
        return 0.0
    shortest = max(0.1, min(a_e - a_s, b_e - b_s))
    return inter / shortest


def _build_windows_from_segments(
    segments: list[dict[str, Any]],
    min_dur: float,
    max_dur: float,
) -> list[dict[str, Any]]:
    """Kelompokkan segmen berurutan menjadi kandidat klip sesuai rentang durasi."""
    if not segments:
        return []
    windows: list[dict[str, Any]] = []
    n = len(segments)
    for i in range(n):
        s = float(segments[i]["start_s"])
        e = float(segments[i]["end_s"])
        texts = [str(segments[i].get("transcript_excerpt") or segments[i].get("hook_text") or "")]
        max_int = float(segments[i].get("interesting_score") or 60.0)
        j = i
        while (e - s) < min_dur and j + 1 < n:
            j += 1
            next_e = float(segments[j]["end_s"])
            if (next_e - s) > max_dur and (e - s) >= min_dur * 0.7:
                break
            e = next_e
            texts.append(str(segments[j].get("transcript_excerpt") or segments[j].get("hook_text") or ""))
            max_int = max(max_int, float(segments[j].get("interesting_score") or 60.0))
        if (e - s) > max_dur:
            e = s + max_dur
        windows.append({
            "start_s": round(s, 2),
            "end_s": round(max(s + 2.0, e), 2),
            "hook_text": str(segments[i].get("hook_text") or "").strip(),
            "topic": str(segments[i].get("topic") or "").strip(),
            "role": str(segments[i].get("storytelling_role") or "body"),
            "excerpt": " ".join(t for t in texts if t)[:350],
            "base_interest": max_int,
        })
    return windows


def _score_candidate_local(win: dict[str, Any]) -> dict[str, Any]:
    hook = min(98.0, float(win["base_interest"]) + (8.0 if win["role"] == "hook" else 0.0))
    ctx = 84.0 if len(win["excerpt"].split()) >= 10 else 70.0
    flow = 86.0 if win["role"] in ("hook", "climax") else 76.0
    val = min(95.0, float(win["base_interest"]) * 0.95 + 4.0)
    total = round(hook * 0.35 + ctx * 0.20 + flow * 0.20 + val * 0.25, 1)
    return {
        "hook_score": round(hook, 1),
        "context_score": round(ctx, 1),
        "flow_score": round(flow, 1),
        "value_score": round(val, 1),
        "total_score": total,
        "rationale": f"Segmen {win['role']} pada topik '{win['topic'] or 'inti'}' dengan skor ketertarikan {win['base_interest']:.0f}.",
    }


def select_clips_for_analysis(
    analysis_id: str,
    campaign_id: str | None = None,
    min_duration_s: float = 20.0,
    max_duration_s: float = 60.0,
    output_limit: int = 5,
    use_ai_scoring: bool = True,
    ai_client: AutoClipperAIProvider | None = None,
) -> list[dict[str, Any]]:
    """Pilih kandidat klip terbaik dari hasil AI Analyzer dengan scoring & deteksi duplikat."""
    analysis = ai_analyzer.get_analysis(analysis_id)
    if not analysis:
        raise KeyError("Analisis tidak ditemukan")

    segs = analysis.get("segments") or []
    if not segs:
        raise ValueError("Analisis tidak memiliki segmen")

    cid_eff = campaign_id or analysis.get("campaign_id")
    if cid_eff:
        rule = db.one("SELECT * FROM campaign_rules WHERE campaign_id=?", (cid_eff,))
        if rule:
            min_duration_s = float(rule.get("min_duration_s") or min_duration_s)
            max_duration_s = float(rule.get("max_duration_s") or max_duration_s)

    windows = _build_windows_from_segments(segs, max(5.0, min_duration_s), max(10.0, max_duration_s))
    if not windows:
        return []

    # Cek klip existing di sesi yang sama untuk deteksi duplikat
    existing_clips = db.all_(
        "SELECT start_s, end_s FROM clips WHERE session_id=?",
        (analysis["session_id"],),
    )

    scored_items: list[tuple[dict[str, Any], dict[str, Any]]] = []
    client = ai_client or AutoClipperAIProvider()
    ai_scores_map: dict[int, dict[str, Any]] = {}

    if use_ai_scoring:
        try:
            prompt_list = "\n".join(
                f"{idx}: [{w['start_s']}-{w['end_s']}] ({w['role']}) {w['excerpt'][:180]}"
                for idx, w in enumerate(windows[:12])
            )
            res = client.chat(
                "Beri skor 0-100 untuk kandidat klip. Balas HANYA JSON: "
                '{"scores":[{"idx":0,"hook_score":80,"context_score":80,"flow_score":80,"value_score":80,"rationale":"..."}]}',
                prompt_list,
                operation="score_candidates",
                session_id=analysis["session_id"],
                json_mode=True,
            )
            raw = ai_analyzer._extract_json(res.text)
            for sc in (raw.get("scores") or []) if isinstance(raw, dict) else []:
                if isinstance(sc, dict) and "idx" in sc:
                    ai_scores_map[int(sc["idx"])] = sc
        except Exception as exc:  # noqa: BLE001
            log.warning("AI scoring fallback lokal: %s", exc)

    for idx, win in enumerate(windows):
        ai_sc = ai_scores_map.get(idx)
        if ai_sc:
            hk = max(0.0, min(100.0, float(ai_sc.get("hook_score") or 70)))
            ct = max(0.0, min(100.0, float(ai_sc.get("context_score") or 70)))
            fl = max(0.0, min(100.0, float(ai_sc.get("flow_score") or 70)))
            vl = max(0.0, min(100.0, float(ai_sc.get("value_score") or 70)))
            sc_dict = {
                "hook_score": round(hk, 1),
                "context_score": round(ct, 1),
                "flow_score": round(fl, 1),
                "value_score": round(vl, 1),
                "total_score": round(hk * 0.35 + ct * 0.20 + fl * 0.20 + vl * 0.25, 1),
                "rationale": str(ai_sc.get("rationale") or "")[:300],
            }
        else:
            sc_dict = _score_candidate_local(win)
        scored_items.append((win, sc_dict))

    # Urutkan skor tertinggi dulu
    scored_items.sort(key=lambda x: x[1]["total_score"], reverse=True)

    conn = db.conn()
    conn.execute("DELETE FROM clip_candidates WHERE analysis_id=?", (analysis_id,))

    chosen_ranges: list[tuple[float, float]] = [(float(c["start_s"]), float(c["end_s"])) for c in existing_clips]
    limit = max(1, min(30, int(output_limit)))
    rank = 0
    for win, sc_dict in scored_items:
        is_dup = any(_overlap_ratio(win["start_s"], win["end_s"], rs, re_) >= 0.5 for rs, re_ in chosen_ranges)
        if not is_dup and rank >= limit:
            continue
        if not is_dup:
            rank += 1
            chosen_ranges.append((win["start_s"], win["end_s"]))
        cand_id = db.new_id()
        conn.execute(
            """INSERT INTO clip_candidates
               (id, analysis_id, campaign_id, clip_id, start_s, end_s, is_duplicate, rank_order, status, created_at)
               VALUES (?,?,?,?,?,?,?,?,?,?)""",
            (
                cand_id, analysis_id, cid_eff, None, win["start_s"], win["end_s"],
                1 if is_dup else 0, rank if not is_dup else 999, "rejected" if is_dup else "candidate", db.now(),
            ),
        )
        conn.execute(
            """INSERT INTO ai_scoring
               (id, candidate_id, hook_score, context_score, flow_score, value_score, total_score, rationale)
               VALUES (?,?,?,?,?,?,?,?)""",
            (
                db.new_id(), cand_id, sc_dict["hook_score"], sc_dict["context_score"],
                sc_dict["flow_score"], sc_dict["value_score"], sc_dict["total_score"], sc_dict["rationale"],
            ),
        )
    conn.commit()
    return list_candidates(analysis_id)


def list_candidates(analysis_id: str) -> list[dict[str, Any]]:
    return db.all_(
        """SELECT cc.*, sc.hook_score, sc.context_score, sc.flow_score, sc.value_score, sc.total_score, sc.rationale
           FROM clip_candidates cc
           LEFT JOIN ai_scoring sc ON sc.candidate_id = cc.id
           WHERE cc.analysis_id=?
           ORDER BY cc.is_duplicate ASC, cc.rank_order ASC, sc.total_score DESC""",
        (analysis_id,),
    )


def promote_candidate_to_clip(candidate_id: str, format_type: str = "face916") -> dict[str, Any]:
    """Konversi kandidat klip menjadi baris nyata di tabel `clips` agar siap dirender FFmpeg."""
    cand = db.one(
        """SELECT cc.*, a.session_id, sc.hook_score, sc.flow_score, sc.value_score, sc.total_score, sc.rationale
           FROM clip_candidates cc
           JOIN ai_analyses a ON a.id = cc.analysis_id
           LEFT JOIN ai_scoring sc ON sc.candidate_id = cc.id
           WHERE cc.id=?""",
        (candidate_id,),
    )
    if not cand:
        raise KeyError("Kandidat klip tidak ditemukan")
    if cand.get("clip_id"):
        existing = db.one("SELECT * FROM clips WHERE id=?", (cand["clip_id"],))
        if existing:
            return existing

    meta = db.one("SELECT * FROM clip_metadata WHERE candidate_id=? ORDER BY created_at DESC LIMIT 1", (candidate_id,))
    max_rank_row = db.one("SELECT COALESCE(MAX(rank), 0) AS mr FROM clips WHERE session_id=?", (cand["session_id"],))
    next_rank = int((max_rank_row or {}).get("mr") or 0) + 1
    clip_id = db.new_id()
    now = db.now()

    hook_title = (meta.get("title") if meta else "") or f"Momen Unggulan #{next_rank}"
    social_caption = (meta.get("caption") if meta else "") or ""

    conn = db.conn()
    conn.execute(
        """INSERT INTO clips
           (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value,
            reason, hook_title, social_caption, format, status, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,'pending',?,?)""",
        (
            clip_id,
            cand["session_id"],
            next_rank,
            float(cand["start_s"]),
            float(cand["end_s"]),
            int(round(float(cand.get("total_score") or 75))),
            int(round(float(cand.get("hook_score") or 75))),
            int(round(float(cand.get("flow_score") or 75))),
            int(round(float(cand.get("value_score") or 75))),
            cand.get("rationale") or "",
            hook_title[:80],
            social_caption,
            format_type,
            now,
            now,
        ),
    )
    conn.execute("UPDATE clip_candidates SET clip_id=?, status='approved' WHERE id=?", (clip_id, candidate_id))
    if meta:
        conn.execute("UPDATE clip_metadata SET clip_id=?, updated_at=? WHERE id=?", (clip_id, now, meta["id"]))
    conn.commit()
    return db.one("SELECT * FROM clips WHERE id=?", (clip_id,)) or {}
