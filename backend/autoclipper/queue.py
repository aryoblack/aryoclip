"""Persistent Asynchronous Job Queue & Campaign Scheduler untuk AI Auto Clipper."""
from __future__ import annotations

from datetime import datetime
import json
from pathlib import Path
import queue
import threading
import time
from typing import Any

from autoclipper import (
    ai_analyzer,
    campaign,
    clip_editor,
    clip_selector,
    metadata_generator,
    quality_control,
    settings as ac_settings,
    transcription,
)
import db
from logging_util import get_logger, redact_secrets
from proc import Cancelled, Job

log = get_logger("aryoclip.autoclipper.queue")

_job_q: queue.Queue[str] = queue.Queue()
_active_procs: dict[str, Job] = {}
_procs_lock = threading.Lock()
_worker_started = False
_worker_lock = threading.Lock()
_last_cron_minute: str = ""


def _update_job(job_id: str, **fields: Any) -> None:
    if not fields:
        return
    fields["updated_at"] = db.now()
    cols = ", ".join(f"{k}=?" for k in fields)
    db.exec_(f"UPDATE autoclipper_jobs SET {cols} WHERE id=?", [*fields.values(), job_id])


def enqueue_job(
    job_type: str,
    payload: dict[str, Any] | None = None,
    campaign_id: str | None = None,
    session_id: str | None = None,
    source_id: str | None = None,
    clip_id: str | None = None,
    max_attempts: int = 3,
    idempotency_key: str | None = None,
) -> dict[str, Any]:
    if job_type not in ("campaign_run", "source_ingest", "clip_auto_edit", "full_session_auto"):
        raise ValueError(f"job_type tidak dikenal: {job_type}")

    target_part = f"{campaign_id or ''}:{session_id or ''}:{source_id or ''}:{clip_id or ''}"
    idem = idempotency_key or f"{job_type}:{target_part}"

    existing = db.one("SELECT * FROM autoclipper_jobs WHERE idempotency_key=?", (idem,))
    if existing:
        if existing["status"] in ("pending", "running", "retry_wait"):
            return existing
        # Jika job lama sudah selesai/gagal/batal, hapus baris lama agar dapat dijalankan ulang dengan idempotency key yang sama
        db.exec_("DELETE FROM autoclipper_jobs WHERE id=?", (existing["id"],))

    jid = db.new_id()
    now = db.now()
    db.exec_(
        """INSERT INTO autoclipper_jobs
           (id, job_type, campaign_id, session_id, source_id, clip_id, status, progress,
            current_step, attempts, max_attempts, idempotency_key, payload_json, result_json,
            created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (
            jid,
            job_type,
            campaign_id,
            session_id,
            source_id,
            clip_id,
            "pending",
            0.0,
            "Dalam antrean",
            0,
            max(1, min(5, int(max_attempts))),
            idem,
            json.dumps(payload or {}),
            "{}",
            now,
            now,
        ),
    )
    _job_q.put(jid)
    return get_job(jid) or {}


def get_job(job_id: str) -> dict[str, Any] | None:
    row = db.one("SELECT * FROM autoclipper_jobs WHERE id=?", (job_id,))
    if not row:
        return None
    for col, dst in (("payload_json", "payload"), ("result_json", "result")):
        try:
            row[dst] = json.loads(row.get(col) or "{}")
        except json.JSONDecodeError:
            row[dst] = {}
    return row


def list_jobs(campaign_id: str | None = None, limit: int = 50) -> list[dict[str, Any]]:
    lim = max(1, min(200, int(limit)))
    if campaign_id:
        rows = db.all_(
            """SELECT j.*, c.name AS campaign_name
               FROM autoclipper_jobs j
               LEFT JOIN campaigns c ON c.id = j.campaign_id
               WHERE j.campaign_id=?
               ORDER BY j.created_at DESC LIMIT ?""",
            (campaign_id, lim),
        )
    else:
        rows = db.all_(
            """SELECT j.*, c.name AS campaign_name
               FROM autoclipper_jobs j
               LEFT JOIN campaigns c ON c.id = j.campaign_id
               ORDER BY j.created_at DESC LIMIT ?""",
            (lim,),
        )
    for r in rows:
        try:
            r["result"] = json.loads(r.get("result_json") or "{}")
        except json.JSONDecodeError:
            r["result"] = {}
    return rows


def cancel_job(job_id: str) -> dict[str, Any]:
    job = get_job(job_id)
    if not job:
        raise KeyError("Job tidak ditemukan")
    if job["status"] == "completed":
        raise ValueError("Job yang sudah selesai tidak dapat dibatalkan")
    with _procs_lock:
        proc_job = _active_procs.get(job_id)
        if proc_job:
            proc_job.cancel()
    _update_job(job_id, status="cancelled", current_step="Dibatalkan")
    return get_job(job_id) or {}


def retry_job(job_id: str) -> dict[str, Any]:
    job = get_job(job_id)
    if not job:
        raise KeyError("Job tidak ditemukan")
    if job["status"] == "running":
        raise ValueError("Job masih sedang berjalan")
    _update_job(job_id, status="pending", attempts=0, progress=0.0, current_step="Dijadwalkan ulang", last_error=None)
    _job_q.put(job_id)
    return get_job(job_id) or {}


def _run_full_session_auto(
    session_id: str,
    payload: dict[str, Any],
    proc_job: Job,
    prog_cb: Any,
) -> dict[str, Any]:
    cfg = ac_settings.get_ac_settings()
    tpl_id = payload.get("template_id") or cfg["default_template_id"]
    lang = payload.get("language") or "id"
    auto_edit = bool(payload.get("auto_edit", cfg["auto_edit_on_run"]))
    run_qc = bool(payload.get("run_qc", cfg["auto_qc_on_run"]))
    limit = int(payload.get("output_limit") or 3)

    prog_cb(10.0, "Memastikan transkrip video")
    transcription.ensure_session_transcript(session_id, engine_mode=payload.get("whisper_engine"), job=proc_job)

    proc_job.check()
    prog_cb(35.0, "Menganalisis momen & topik")
    analysis = ai_analyzer.analyze_session(session_id)

    proc_job.check()
    prog_cb(55.0, "Memilih & meranking kandidat klip")
    cands = clip_selector.select_clips_for_analysis(
        analysis["id"],
        min_duration_s=float(payload.get("min_duration_s") or 20),
        max_duration_s=float(payload.get("max_duration_s") or 60),
        output_limit=limit,
    )
    valid = [c for c in cands if not c.get("is_duplicate")]
    clip_ids: list[str] = []
    qc_passed = 0
    for idx, c in enumerate(valid):
        proc_job.check()
        prog_cb(60.0 + (idx / max(1, len(valid))) * 35.0, f"Memproses klip #{idx + 1}/{len(valid)}")
        metadata_generator.generate_metadata_for_candidate(c["id"], language=lang)
        cl = clip_selector.promote_candidate_to_clip(c["id"])
        if auto_edit:
            src_p = Path((db.one("SELECT source_path FROM sessions WHERE id=?", (session_id,)) or {}).get("source_path") or "")
            if src_p.is_file():
                cl = clip_editor.auto_edit_clip(cl["id"], template_id=tpl_id, generate_thumb=True)
        if run_qc:
            qc = quality_control.validate_clip_qc(cl["id"])
            if qc["passed"]:
                qc_passed += 1
        clip_ids.append(cl["id"])

    prog_cb(100.0, "Selesai")
    return {"session_id": session_id, "analysis_id": analysis["id"], "clip_ids": clip_ids, "qc_passed": qc_passed}


def _execute_job(job_id: str) -> None:
    row = get_job(job_id)
    if not row or row["status"] in ("cancelled", "completed"):
        return

    attempt = int(row.get("attempts") or 0) + 1
    proc_job = Job()
    with _procs_lock:
        _active_procs[job_id] = proc_job

    def _prog(pct: float, step: str) -> None:
        _update_job(job_id, progress=round(max(0.0, min(100.0, float(pct))), 1), current_step=str(step)[:160])

    _update_job(job_id, status="running", attempts=attempt, current_step="Memulai pemrosesan", last_error=None)
    payload = row.get("payload") or {}
    cfg = ac_settings.get_ac_settings()

    try:
        jtype = row["job_type"]
        if jtype == "source_ingest":
            src_id = row.get("source_id") or payload.get("source_id")
            if not src_id:
                raise ValueError("source_id kosong")
            _prog(10.0, "Mengambil & mentranskripsi sumber video")
            sid = campaign.ensure_source_session(src_id, proc_job=proc_job, on_progress=_prog)
            _update_job(job_id, session_id=sid)
            cid = row.get("campaign_id")
            res: dict[str, Any] = {"source_id": src_id, "session_id": sid}
            if cid and payload.get("run_campaign", True):
                c_res = campaign.execute_campaign_full(
                    cid,
                    sid,
                    language=payload.get("language") or "id",
                    auto_edit=bool(payload.get("auto_edit", cfg["auto_edit_on_run"])),
                    run_qc=bool(payload.get("run_qc", cfg["auto_qc_on_run"])),
                    proc_job=proc_job,
                    on_progress=_prog,
                )
                res["clip_ids"] = [c["id"] for c in c_res.get("clips") or []]
                res["candidates_count"] = c_res.get("candidates_count", 0)

        elif jtype == "campaign_run":
            cid = row.get("campaign_id") or payload.get("campaign_id")
            if not cid:
                raise ValueError("campaign_id kosong")
            sid = row.get("session_id") or payload.get("session_id")
            auto_ed = bool(payload.get("auto_edit", cfg["auto_edit_on_run"]))
            run_qc = bool(payload.get("run_qc", cfg["auto_qc_on_run"]))
            lang = payload.get("language") or "id"

            if sid:
                c_res = campaign.execute_campaign_full(
                    cid, sid, language=lang, auto_edit=auto_ed, run_qc=run_qc, proc_job=proc_job, on_progress=_prog
                )
                res = {
                    "campaign_id": cid,
                    "session_id": sid,
                    "analysis_id": c_res["analysis_id"],
                    "clip_ids": [c["id"] for c in c_res.get("clips") or []],
                }
            else:
                # Jalankan seluruh sumber campaign (pending atau yang sudah punya session_id)
                sources = db.all_(
                    "SELECT * FROM campaign_sources WHERE campaign_id=? AND source_type IN ('url','file') ORDER BY created_at ASC",
                    (cid,),
                )
                if not sources:
                    raise ValueError("Campaign belum memiliki sumber video (URL/File) atau session_id")
                all_clips: list[str] = []
                for idx, srow in enumerate(sources):
                    proc_job.check()
                    _prog(5.0 + (idx / len(sources)) * 90.0, f"Memproses sumber {idx + 1}/{len(sources)}")
                    s_sid = campaign.ensure_source_session(srow["id"], proc_job=proc_job)
                    c_res = campaign.execute_campaign_full(
                        cid, s_sid, language=lang, auto_edit=auto_ed, run_qc=run_qc, proc_job=proc_job
                    )
                    all_clips.extend(c["id"] for c in c_res.get("clips") or [])
                res = {"campaign_id": cid, "sources_processed": len(sources), "clip_ids": all_clips}

        elif jtype == "clip_auto_edit":
            clid = row.get("clip_id") or payload.get("clip_id")
            if not clid:
                raise ValueError("clip_id kosong")
            _prog(25.0, "Merender video vertikal 9:16 & thumbnail")
            cl = clip_editor.auto_edit_clip(
                clid,
                template_id=payload.get("template_id"),
                generate_thumb=bool(payload.get("generate_thumb", True)),
                thumb_text=payload.get("thumb_text"),
            )
            qc = quality_control.validate_clip_qc(clid, campaign_id=row.get("campaign_id"))
            res = {"clip_id": clid, "output_path": cl.get("output_path"), "qc_passed": qc["passed"]}

        else:  # full_session_auto
            sid = row.get("session_id") or payload.get("session_id")
            if not sid:
                raise ValueError("session_id kosong")
            res = _run_full_session_auto(sid, payload, proc_job, _prog)

        _update_job(
            job_id,
            status="completed",
            progress=100.0,
            current_step="Selesai",
            result_json=json.dumps(res),
            last_error=None,
        )
    except Cancelled:
        _update_job(job_id, status="cancelled", current_step="Dibatalkan")
    except Exception as exc:  # noqa: BLE001
        if proc_job.cancelled.is_set():
            _update_job(job_id, status="cancelled", current_step="Dibatalkan")
        else:
            err = redact_secrets(str(exc))
            max_att = int(row.get("max_attempts") or 3)
            if attempt < max_att:
                _update_job(job_id, status="retry_wait", current_step=f"Menunggu retry ({attempt}/{max_att})", last_error=err)
                _job_q.put(job_id)
            else:
                log.error("AutoClipper job %s failed permanently: %s", job_id, err)
                _update_job(job_id, status="failed", current_step="Gagal", last_error=err)
    finally:
        with _procs_lock:
            _active_procs.pop(job_id, None)


def _cron_field_matches(expr: str, val: int) -> bool:
    expr = expr.strip()
    if expr == "*":
        return True
    if expr.startswith("*/") and expr[2:].isdigit():
        step = int(expr[2:])
        return step > 0 and (val % step == 0)
    for part in expr.split(","):
        if part.isdigit() and int(part) == val:
            return True
    return False


def cron_matches_now(cron_expr: str, dt: datetime | None = None) -> bool:
    """Evaluasi ekspresi jadwal sederhana (@hourly, @daily, atau 5-field cron standar)."""
    raw = (cron_expr or "").strip().lower()
    if not raw:
        return False
    now_dt = dt or datetime.now()
    if raw == "@hourly":
        return now_dt.minute == 0
    if raw == "@daily":
        return now_dt.hour == 0 and now_dt.minute == 0
    parts = raw.split()
    if len(parts) != 5:
        return False
    vals = (now_dt.minute, now_dt.hour, now_dt.day, now_dt.month, (now_dt.weekday() + 1) % 7)
    return all(_cron_field_matches(p, v) for p, v in zip(parts, vals))


def _check_scheduled_campaigns() -> None:
    global _last_cron_minute
    if not ac_settings.get_ac_settings().get("scheduler_enabled", True):
        return
    now_dt = datetime.now()
    minute_key = now_dt.strftime("%Y-%m-%d %H:%M")
    if minute_key == _last_cron_minute:
        return
    _last_cron_minute = minute_key

    active = db.all_("SELECT id, schedule_cron FROM campaigns WHERE status='active' AND schedule_cron != ''")
    for camp in active:
        if cron_matches_now(camp["schedule_cron"], now_dt):
            pending_sources = db.all_(
                "SELECT id FROM campaign_sources WHERE campaign_id=? AND status='pending' AND source_type IN ('url','file')",
                (camp["id"],),
            )
            for s in pending_sources:
                try:
                    enqueue_job(
                        "source_ingest",
                        campaign_id=camp["id"],
                        source_id=s["id"],
                        payload={"run_campaign": True},
                    )
                except Exception:  # noqa: BLE001
                    pass


def _worker_loop() -> None:
    while True:
        try:
            jid = _job_q.get(timeout=2.0)
            _execute_job(jid)
            _job_q.task_done()
        except queue.Empty:
            try:
                _check_scheduled_campaigns()
                due = db.all_(
                    "SELECT id FROM autoclipper_jobs WHERE status IN ('pending','retry_wait') ORDER BY created_at ASC LIMIT 5"
                )
                for r in due:
                    _execute_job(r["id"])
            except Exception:  # noqa: BLE001
                pass
            time.sleep(1.0)


def start_autoclipper_worker() -> None:
    global _worker_started
    with _worker_lock:
        if _worker_started:
            return
        _worker_started = True
        # Resume job yang terputus ketika aplikasi ditutup/restart
        interrupted = db.all_("SELECT id, status FROM autoclipper_jobs WHERE status IN ('pending','running','retry_wait')")
        for r in interrupted:
            if r["status"] == "running":
                _update_job(r["id"], status="pending", current_step="Dilanjutkan setelah restart")
            _job_q.put(r["id"])
        threading.Thread(target=_worker_loop, daemon=True, name="ac-job-worker").start()
