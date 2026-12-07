"""Campaign Manager: CRUD campaign, rules, sources, validasi keamanan & orkestrasi full pipeline."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from autoclipper import (
    ai_analyzer,
    clip_editor,
    clip_selector,
    metadata_generator,
    quality_control,
    settings as ac_settings,
    transcription,
)
from config import PROVIDERS
import db
import pipeline
from proc import Cancelled, Job

_VALID_STATUSES = {"draft", "active", "paused", "completed"}
_VALID_PLATFORMS = {"youtube", "tiktok", "instagram"}


def _hydrate_campaign(c: dict[str, Any]) -> dict[str, Any]:
    try:
        c["target_platforms"] = json.loads(c.get("target_platforms_json") or "[]")
    except json.JSONDecodeError:
        c["target_platforms"] = []
    rule = db.one("SELECT * FROM campaign_rules WHERE campaign_id=?", (c["id"],))
    if rule:
        for col, dst in (
            ("required_hashtags_json", "required_hashtags"),
            ("required_mentions_json", "required_mentions"),
            ("editing_rules_json", "editing_rules"),
        ):
            try:
                rule[dst] = json.loads(rule.get(col) or ("{}" if dst == "editing_rules" else "[]"))
            except json.JSONDecodeError:
                rule[dst] = {} if dst == "editing_rules" else []
    c["rules"] = rule
    c["sources"] = db.all_(
        "SELECT * FROM campaign_sources WHERE campaign_id=? ORDER BY created_at DESC",
        (c["id"],),
    )
    cnt_row = db.one(
        "SELECT COUNT(*) AS cnt FROM clip_candidates WHERE campaign_id=? AND clip_id IS NOT NULL",
        (c["id"],),
    )
    c["clips_count"] = int((cnt_row or {}).get("cnt") or 0)
    return c


def list_campaigns() -> list[dict[str, Any]]:
    rows = db.all_("SELECT * FROM campaigns ORDER BY updated_at DESC")
    return [_hydrate_campaign(r) for r in rows]


def get_campaign(campaign_id: str) -> dict[str, Any] | None:
    row = db.one("SELECT * FROM campaigns WHERE id=?", (campaign_id,))
    return _hydrate_campaign(row) if row else None


def create_campaign(data: dict[str, Any]) -> dict[str, Any]:
    name = str(data.get("name") or "").strip()
    if not name:
        raise ValueError("Nama campaign wajib diisi")
    status = str(data.get("status") or "draft").lower()
    if status not in _VALID_STATUSES:
        status = "draft"
    platforms = [p for p in (data.get("target_platforms") or ["youtube"]) if p in _VALID_PLATFORMS]
    if not platforms:
        platforms = ["youtube"]
    limit = max(1, min(30, int(data.get("output_limit") or 5)))

    rules = data.get("rules") or {}
    min_d = max(5, min(120, int(rules.get("min_duration_s") or 20)))
    max_d_raw = int(rules.get("max_duration_s") or 60)
    if max_d_raw < min_d:
        raise ValueError("Durasi maksimal tidak boleh lebih kecil dari durasi minimal")
    max_d = max(min_d, min(180, max_d_raw))

    hashtags = [str(x).strip() for x in (rules.get("required_hashtags") or []) if str(x).strip()]
    mentions = [str(x).strip() for x in (rules.get("required_mentions") or []) if str(x).strip()]
    editing = rules.get("editing_rules") or {"template_id": ac_settings.get_ac_settings()["default_template_id"]}
    qc_strict = 1 if rules.get("qc_strict", True) else 0

    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO campaigns
           (id, name, description, status, schedule_cron, target_platforms_json, output_limit, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?)""",
        (
            cid,
            name[:100],
            str(data.get("description") or "").strip(),
            status,
            str(data.get("schedule_cron") or "").strip(),
            json.dumps(platforms),
            limit,
            now,
            now,
        ),
    )
    conn.execute(
        """INSERT INTO campaign_rules
           (id, campaign_id, min_duration_s, max_duration_s, required_hashtags_json,
            required_mentions_json, editing_rules_json, qc_strict, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?)""",
        (
            db.new_id(), cid, min_d, max_d, json.dumps(hashtags),
            json.dumps(mentions), json.dumps(editing), qc_strict, now,
        ),
    )
    conn.commit()
    return get_campaign(cid) or {}


def update_campaign(campaign_id: str, data: dict[str, Any]) -> dict[str, Any]:
    cur = get_campaign(campaign_id)
    if not cur:
        raise KeyError("Campaign tidak ditemukan")
    fields: dict[str, Any] = {}
    if "name" in data and data["name"] is not None:
        n = str(data["name"]).strip()
        if not n:
            raise ValueError("Nama campaign tidak boleh kosong")
        fields["name"] = n[:100]
    if "description" in data and data["description"] is not None:
        fields["description"] = str(data["description"]).strip()
    if "status" in data and str(data["status"]).lower() in _VALID_STATUSES:
        fields["status"] = str(data["status"]).lower()
    if "schedule_cron" in data and data["schedule_cron"] is not None:
        fields["schedule_cron"] = str(data["schedule_cron"]).strip()
    if "target_platforms" in data and isinstance(data["target_platforms"], list):
        plats = [p for p in data["target_platforms"] if p in _VALID_PLATFORMS]
        if plats:
            fields["target_platforms_json"] = json.dumps(plats)
    if "output_limit" in data and data["output_limit"] is not None:
        fields["output_limit"] = max(1, min(30, int(data["output_limit"])))
    if fields:
        db.update("campaigns", campaign_id, fields)

    if isinstance(data.get("rules"), dict) and cur.get("rules"):
        r = data["rules"]
        cur_rules = cur["rules"]
        new_min = max(5, min(120, int(r["min_duration_s"]))) if "min_duration_s" in r else int(cur_rules["min_duration_s"])
        new_max = max(5, min(180, int(r["max_duration_s"]))) if "max_duration_s" in r else int(cur_rules["max_duration_s"])
        if new_min > new_max:
            raise ValueError("Durasi minimal tidak boleh lebih besar dari durasi maksimal")

        rfields: dict[str, Any] = {}
        if "min_duration_s" in r:
            rfields["min_duration_s"] = new_min
        if "max_duration_s" in r:
            rfields["max_duration_s"] = new_max
        if "required_hashtags" in r and isinstance(r["required_hashtags"], list):
            rfields["required_hashtags_json"] = json.dumps([str(x).strip() for x in r["required_hashtags"] if str(x).strip()])
        if "required_mentions" in r and isinstance(r["required_mentions"], list):
            rfields["required_mentions_json"] = json.dumps([str(x).strip() for x in r["required_mentions"] if str(x).strip()])
        if "editing_rules" in r and isinstance(r["editing_rules"], dict):
            rfields["editing_rules_json"] = json.dumps(r["editing_rules"])
        if "qc_strict" in r:
            rfields["qc_strict"] = 1 if r["qc_strict"] else 0
        if rfields:
            rfields["updated_at"] = db.now()
            cols = ", ".join(f"{k}=?" for k in rfields)
            db.exec_(f"UPDATE campaign_rules SET {cols} WHERE campaign_id=?", [*rfields.values(), campaign_id])

    return get_campaign(campaign_id) or {}


def delete_campaign(campaign_id: str) -> None:
    if not db.one("SELECT 1 FROM campaigns WHERE id=?", (campaign_id,)):
        raise KeyError("Campaign tidak ditemukan")
    db.exec_("DELETE FROM campaigns WHERE id=?", (campaign_id,))


def add_source(campaign_id: str, data: dict[str, Any]) -> dict[str, Any]:
    if not db.one("SELECT 1 FROM campaigns WHERE id=?", (campaign_id,)):
        raise KeyError("Campaign tidak ditemukan")
    stype = str(data.get("source_type") or "url").lower()
    if stype not in ("url", "file", "channel"):
        raise ValueError("source_type harus url, file, atau channel")

    session_id = (data.get("session_id") or "").strip() or None
    uri = str(data.get("source_uri") or "").strip()

    if session_id:
        sess = db.one("SELECT * FROM sessions WHERE id=?", (session_id,))
        if not sess:
            raise ValueError("session_id tidak ditemukan")
        if not uri:
            uri = str(sess.get("source_url") or sess.get("source_path") or f"session:{session_id}")
            stype = "url" if sess.get("source_type") == "url" else "file"

    if not uri:
        raise ValueError("source_uri wajib diisi")

    if stype == "file" and not session_id:
        from routers.sessions import _check_local_file  # noqa: PLC0415

        uri = _check_local_file(uri)
    elif stype in ("url", "channel") and not uri.lower().startswith(("http://", "https://")):
        raise ValueError("Link sumber harus diawali http:// atau https://")

    sid = db.new_id()
    db.exec_(
        """INSERT INTO campaign_sources
           (id, campaign_id, source_type, source_uri, session_id, license_verified, status, created_at)
           VALUES (?,?,?,?,?,?,?,?)""",
        (
            sid,
            campaign_id,
            stype,
            uri,
            session_id,
            1 if data.get("license_verified", False) else 0,
            "done" if (session_id and db.one("SELECT 1 FROM transcripts WHERE session_id=?", (session_id,))) else "pending",
            db.now(),
        ),
    )
    return db.one("SELECT * FROM campaign_sources WHERE id=?", (sid,)) or {}


def delete_source(campaign_id: str, source_id: str) -> None:
    cur = db.one("SELECT 1 FROM campaign_sources WHERE id=? AND campaign_id=?", (source_id, campaign_id))
    if not cur:
        raise KeyError("Sumber campaign tidak ditemukan")
    db.exec_("DELETE FROM campaign_sources WHERE id=?", (source_id,))


def ensure_source_session(source_id: str, proc_job: Job | None = None, on_progress: Any = None) -> str:
    """Akuisisi video & transkripsi untuk `campaign_sources` hingga memiliki `session_id` bertranskrip."""
    src = db.one("SELECT * FROM campaign_sources WHERE id=?", (source_id,))
    if not src:
        raise KeyError("Sumber campaign tidak ditemukan")
    if src["source_type"] == "channel":
        raise ValueError("Sumber bertipe channel membutuhkan URL video spesifik untuk dieksekusi langsung")

    db.exec_("UPDATE campaign_sources SET status='processing', last_checked_at=? WHERE id=?", (db.now(), source_id))
    try:
        sid = src.get("session_id")
        if not sid or not db.one("SELECT 1 FROM sessions WHERE id=?", (sid,)):
            st = db.get_settings()
            out_dir = pipeline._ensure_output_dir(st.get("output_dir"), st)
            sid = db.new_id()
            is_url = src["source_type"] == "url"
            now = db.now()
            prov_id = st.get("provider") or "groq"
            default_mdl = PROVIDERS.get(prov_id, {}).get("models", ["openai/gpt-oss-120b"])[0]
            db.exec_(
                """INSERT INTO sessions
                   (id, source_type, source_url, source_path, title, provider, model, transcribe_mode,
                    clip_count, clip_duration, stage, output_dir, created_at, updated_at)
                   VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
                (
                    sid,
                    "url" if is_url else "file",
                    src["source_uri"] if is_url else None,
                    None if is_url else src["source_uri"],
                    None if is_url else Path(src["source_uri"]).stem,
                    prov_id,
                    st.get("model") or default_mdl,
                    st.get("transcribe_mode") or "offline",
                    5,
                    "30-60",
                    "transcribe",
                    str(out_dir),
                    now,
                    now,
                ),
            )
            db.exec_("UPDATE campaign_sources SET session_id=? WHERE id=?", (sid, source_id))

        transcription.ensure_session_transcript(sid, job=proc_job, on_progress=on_progress)
        db.update("sessions", sid, {"stage": "done", "error": None})
        db.exec_("UPDATE campaign_sources SET status='done', last_checked_at=? WHERE id=?", (db.now(), source_id))
        return sid
    except Exception:
        db.exec_("UPDATE campaign_sources SET status='failed', last_checked_at=? WHERE id=?", (db.now(), source_id))
        raise


def list_campaign_clips(campaign_id: str) -> list[dict[str, Any]]:
    rows = db.all_(
        """SELECT c.*, cc.id AS candidate_id, cc.rank_order, sc.total_score AS ai_total_score,
                  cm.title AS meta_title, cm.caption AS meta_caption, cm.hashtags_json, cm.cta, cm.thumbnail_text
           FROM clip_candidates cc
           JOIN clips c ON c.id = cc.clip_id
           LEFT JOIN ai_scoring sc ON sc.candidate_id = cc.id
           LEFT JOIN clip_metadata cm ON cm.candidate_id = cc.id
           WHERE cc.campaign_id=? AND cc.is_duplicate=0
           ORDER BY cc.created_at DESC, cc.rank_order ASC""",
        (campaign_id,),
    )
    for r in rows:
        try:
            r["hashtags"] = json.loads(r.get("hashtags_json") or "[]")
        except json.JSONDecodeError:
            r["hashtags"] = []
    return rows


def execute_campaign_full(
    campaign_id: str,
    session_id: str,
    language: str = "id",
    auto_edit: bool = False,
    run_qc: bool = False,
    proc_job: Job | None = None,
    on_progress: Any = None,
) -> dict[str, Any]:
    """Jalankan alur penuh Campaign pada 1 sesi (Analyze -> Select -> Metadata -> Promote -> opsional Auto-Edit & QC)."""
    camp = get_campaign(campaign_id)
    if not camp:
        raise KeyError("Campaign tidak ditemukan")
    j = proc_job or Job()
    rules = camp.get("rules") or {}
    editing = rules.get("editing_rules") or {}
    tpl_id = editing.get("template_id") or ac_settings.get_ac_settings()["default_template_id"]

    j.check()
    if on_progress:
        on_progress(15.0, "Menyiapkan transkrip video")
    if not db.one("SELECT 1 FROM transcripts WHERE session_id=?", (session_id,)):
        transcription.ensure_session_transcript(session_id, job=j)

    j.check()
    if on_progress:
        on_progress(35.0, "Menganalisis topik, hook & storytelling arc")
    analysis = ai_analyzer.analyze_session(session_id, campaign_id=campaign_id)

    j.check()
    if on_progress:
        on_progress(55.0, "Memilih kandidat klip terbaik")
    candidates = clip_selector.select_clips_for_analysis(
        analysis["id"],
        campaign_id=campaign_id,
        min_duration_s=float(rules.get("min_duration_s") or 20),
        max_duration_s=float(rules.get("max_duration_s") or 60),
        output_limit=int(camp.get("output_limit") or 5),
    )

    valid_cands = [c for c in candidates if not c.get("is_duplicate")]
    promoted_clips: list[dict[str, Any]] = []
    qc_reports: list[dict[str, Any]] = []

    total_c = max(1, len(valid_cands))
    for idx, c in enumerate(valid_cands):
        j.check()
        pct_base = 60.0 + (idx / total_c) * 35.0
        if on_progress:
            on_progress(pct_base, f"Membuat metadata & klip #{idx + 1}/{total_c}")
        metadata_generator.generate_metadata_for_candidate(c["id"], language=language)
        clip = clip_selector.promote_candidate_to_clip(c["id"])
        if tpl_id:
            try:
                clip = clip_editor.apply_template_to_clip(clip["id"], tpl_id)
            except KeyError:
                pass
        if auto_edit:
            src_file = Path((db.one("SELECT source_path FROM sessions WHERE id=?", (session_id,)) or {}).get("source_path") or "")
            if src_file.is_file():
                clip = clip_editor.auto_edit_clip(clip["id"], template_id=tpl_id, generate_thumb=True)
        if run_qc:
            qc_reports.append(quality_control.validate_clip_qc(clip["id"], campaign_id=campaign_id))
        promoted_clips.append(clip)

    if on_progress:
        on_progress(100.0, "Selesai")
    return {
        "campaign_id": campaign_id,
        "session_id": session_id,
        "analysis_id": analysis["id"],
        "candidates_count": len(valid_cands),
        "clips": promoted_clips,
        "qc_reports": qc_reports,
    }


def run_campaign_for_session(
    campaign_id: str,
    session_id: str,
    language: str = "id",
    auto_edit: bool = False,
    run_qc: bool = False,
) -> dict[str, Any]:
    """Kompatibilitas pemanggilan langsung pada sesi."""
    return execute_campaign_full(
        campaign_id,
        session_id,
        language=language,
        auto_edit=auto_edit,
        run_qc=run_qc,
    )
