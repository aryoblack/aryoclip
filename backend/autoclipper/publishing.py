"""Publishing Center: OAuth account refs, official platform publishers, persistent queue, retry & idempotency."""
from __future__ import annotations

import json
from pathlib import Path
import queue
import threading
import time
from typing import Any

import httpx

from autoclipper import quality_control
import db
import keys
from logging_util import get_logger, redact_secrets

log = get_logger("aryoclip.autoclipper.publishing")

_VALID_PLATFORMS = {"youtube", "tiktok", "instagram"}
_pub_queue: queue.Queue[str] = queue.Queue()
_worker_started = False
_worker_lock = threading.Lock()


# ---------- Account & Credential Refs (Token disimpan di keyring via keys.py, BUKAN di SQLite) ----------

def connect_account(
    platform: str,
    account_label: str,
    access_token: str,
    external_account_id: str = "",
    scopes: str = "",
    expires_at: str | None = None,
) -> dict[str, Any]:
    plat = (platform or "").lower().strip()
    if plat not in _VALID_PLATFORMS:
        raise ValueError("Platform harus youtube, tiktok, atau instagram")
    lbl = (account_label or "").strip()
    if not lbl:
        raise ValueError("Label akun wajib diisi")
    tok = (access_token or "").strip()
    if not tok:
        raise ValueError("Access token OAuth wajib diisi")

    aid = db.new_id()
    kref = f"pub_{plat}_{aid[:10]}"
    keys.set_(kref, tok)

    now = db.now()
    db.exec_(
        """INSERT INTO publishing_accounts
           (id, platform, account_label, external_account_id, keyring_ref, scopes, status, expires_at, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?)""",
        (aid, plat, lbl[:80], external_account_id.strip(), kref, scopes.strip(), "connected", expires_at, now, now),
    )
    return db.one("SELECT * FROM publishing_accounts WHERE id=?", (aid,)) or {}


def list_accounts() -> list[dict[str, Any]]:
    rows = db.all_("SELECT * FROM publishing_accounts ORDER BY created_at DESC")
    for r in rows:
        r["has_token"] = bool(keys.get(r["keyring_ref"]))
    return rows


def disconnect_account(account_id: str) -> None:
    acc = db.one("SELECT * FROM publishing_accounts WHERE id=?", (account_id,))
    if not acc:
        raise KeyError("Akun publishing tidak ditemukan")
    keys.set_(acc["keyring_ref"], "")
    db.exec_("DELETE FROM publishing_accounts WHERE id=?", (account_id,))


# ---------- Official Platform Publishers ----------

def _publish_youtube(video_path: Path, token: str, payload: dict[str, Any]) -> tuple[str, int]:
    from routers.youtube import _upload_video_file  # noqa: PLC0415

    res = _upload_video_file(
        video_path=video_path,
        access_token=token,
        title=str(payload.get("title") or "AryoClip Short")[:100],
        description=str(payload.get("description") or payload.get("caption") or ""),
        tags=list(payload.get("hashtags") or []),
        privacy_status=str(payload.get("privacy_status") or "private"),
    )
    return str(res.get("id") or ""), 200


def _publish_tiktok(video_path: Path, token: str, payload: dict[str, Any]) -> tuple[str, int]:
    """Official TikTok Content Posting API (v2/post/publish/video/init)."""
    size_bytes = video_path.stat().st_size
    with httpx.Client(timeout=30) as client:
        r = client.post(
            "https://open.tiktokapis.com/v2/post/publish/video/init/",
            headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json; charset=UTF-8"},
            json={
                "post_info": {
                    "title": str(payload.get("caption") or payload.get("title") or "")[:150],
                    "privacy_level": str(payload.get("privacy_status") or "SELF_ONLY").upper(),
                },
                "source_info": {
                    "source": "FILE_UPLOAD",
                    "video_size": size_bytes,
                    "chunk_size": size_bytes,
                    "total_chunk_count": 1,
                },
            },
        )
    if r.status_code not in (200, 201):
        raise RuntimeError(f"TikTok API HTTP {r.status_code}: {redact_secrets(r.text[:200])}")
    data = (r.json() or {}).get("data") or {}
    return str(data.get("publish_id") or ""), r.status_code


def _publish_instagram(video_path: Path, token: str, payload: dict[str, Any], ig_user_id: str) -> tuple[str, int]:
    """Official Instagram Graph API Reels container creation."""
    if not ig_user_id:
        raise RuntimeError("external_account_id (IG User ID) wajib diisi untuk Instagram Graph API")
    video_url = str(payload.get("public_video_url") or "").strip()
    if not video_url:
        raise RuntimeError("Instagram Graph API membutuhkan public_video_url (HTTPS) untuk Reels container")
    with httpx.Client(timeout=30) as client:
        r = client.post(
            f"https://graph.facebook.com/v19.0/{ig_user_id}/media",
            params={
                "media_type": "REELS",
                "video_url": video_url,
                "caption": str(payload.get("caption") or payload.get("title") or ""),
                "access_token": token,
            },
        )
    if r.status_code not in (200, 201):
        raise RuntimeError(f"Instagram API HTTP {r.status_code}: {redact_secrets(r.text[:200])}")
    return str((r.json() or {}).get("id") or ""), r.status_code


# ---------- Persistent Queue, Retry & Idempotency ----------

def _log_job(job_id: str, level: str, message: str, response_code: int | None = None) -> None:
    db.exec_(
        "INSERT INTO publishing_logs (id, job_id, level, message, response_code, created_at) VALUES (?,?,?,?,?,?)",
        (db.new_id(), job_id, level, redact_secrets(message)[:500], response_code, db.now()),
    )


def create_publish_job(
    clip_id: str,
    account_id: str,
    payload: dict[str, Any] | None = None,
    scheduled_at: str | None = None,
    max_attempts: int = 3,
    run_qc: bool = True,
    campaign_id: str | None = None,
) -> dict[str, Any]:
    clip = db.one("SELECT * FROM clips WHERE id=?", (clip_id,))
    if not clip:
        raise KeyError("Klip tidak ditemukan")
    acc = db.one("SELECT * FROM publishing_accounts WHERE id=?", (account_id,))
    if not acc:
        raise KeyError("Akun publishing tidak ditemukan")

    if run_qc:
        qc = quality_control.validate_clip_qc(clip_id, campaign_id=campaign_id)
        if not qc["passed"]:
            raise ValueError(f"Quality Control gagal: {'; '.join(qc['errors'])}")

    idem_key = f"{clip_id}:{account_id}:{acc['platform']}"
    dup = db.one("SELECT id, status FROM publishing_jobs WHERE idempotency_key=?", (idem_key,))
    if dup and dup["status"] in ("pending", "running", "retry_wait", "completed"):
        raise ValueError(f"Duplikat publish dicegah: klip ini sudah terdaftar ({dup['status']})")

    jid = db.new_id()
    now = db.now()
    if dup:
        db.exec_("DELETE FROM publishing_jobs WHERE id=?", (dup["id"],))

    db.exec_(
        """INSERT INTO publishing_jobs
           (id, clip_id, account_id, platform, scheduled_at, status, attempts, max_attempts,
            idempotency_key, payload_json, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?)""",
        (
            jid, clip_id, account_id, acc["platform"], scheduled_at,
            "pending", 0, max(1, min(5, int(max_attempts))),
            idem_key, json.dumps(payload or {}), now, now,
        ),
    )
    _log_job(jid, "info", f"Job publish dibuat untuk platform {acc['platform']}")
    _pub_queue.put(jid)
    return db.one("SELECT * FROM publishing_jobs WHERE id=?", (jid,)) or {}


def _execute_publish_job(job_id: str) -> None:
    job = db.one("SELECT * FROM publishing_jobs WHERE id=?", (job_id,))
    if not job or job["status"] in ("cancelled", "completed"):
        return

    # Hormati scheduled_at jika masih di masa depan
    sched = (job.get("scheduled_at") or "").strip()
    if sched and sched > db.now():
        return

    acc = db.one("SELECT * FROM publishing_accounts WHERE id=?", (job["account_id"],))
    clip = db.one("SELECT * FROM clips WHERE id=?", (job["clip_id"],)) if job.get("clip_id") else None
    if not acc or not clip:
        db.update("publishing_jobs", job_id, {"status": "failed", "last_error": "Akun atau klip tidak ditemukan"})
        _log_job(job_id, "error", "Akun atau klip tidak ditemukan")
        return

    token = keys.get(acc["keyring_ref"])
    if not token:
        db.update("publishing_jobs", job_id, {"status": "failed", "last_error": "Token OAuth tidak tersedia"})
        _log_job(job_id, "error", "Token OAuth tidak tersedia di keyring")
        return

    video_path = Path(clip.get("output_path") or "")
    if not video_path.is_file():
        db.update("publishing_jobs", job_id, {"status": "failed", "last_error": "File video tidak ditemukan"})
        _log_job(job_id, "error", "File video hasil render tidak ditemukan")
        return

    attempt = int(job.get("attempts") or 0) + 1
    db.update("publishing_jobs", job_id, {"status": "running", "attempts": attempt, "last_error": None})

    try:
        payload = json.loads(job.get("payload_json") or "{}")
        plat = job["platform"]
        if plat == "youtube":
            ext_id, code = _publish_youtube(video_path, token, payload)
        elif plat == "tiktok":
            ext_id, code = _publish_tiktok(video_path, token, payload)
        else:
            ext_id, code = _publish_instagram(video_path, token, payload, acc.get("external_account_id") or "")

        db.update("publishing_jobs", job_id, {"status": "completed", "last_error": None})
        _log_job(job_id, "info", f"Berhasil publish (external_id={ext_id})", response_code=code)
    except Exception as exc:  # noqa: BLE001
        err = redact_secrets(str(exc))
        max_att = int(job.get("max_attempts") or 3)
        if attempt < max_att:
            db.update("publishing_jobs", job_id, {"status": "retry_wait", "last_error": err})
            _log_job(job_id, "warning", f"Percobaan {attempt}/{max_att} gagal, akan di-retry: {err}")
            _pub_queue.put(job_id)
        else:
            db.update("publishing_jobs", job_id, {"status": "failed", "last_error": err})
            _log_job(job_id, "error", f"Gagal permanen setelah {attempt} percobaan: {err}")


def _worker_loop() -> None:
    while True:
        try:
            jid = _pub_queue.get(timeout=2.0)
            _execute_publish_job(jid)
            _pub_queue.task_done()
        except queue.Empty:
            # Cek job retry_wait atau pending yang jadwalnya sudah tiba
            due = db.all_(
                "SELECT id FROM publishing_jobs WHERE status IN ('pending','retry_wait') ORDER BY created_at ASC LIMIT 5"
            )
            for r in due:
                _execute_publish_job(r["id"])
            time.sleep(1.0)


def start_publish_worker() -> None:
    global _worker_started
    with _worker_lock:
        if _worker_started:
            return
        _worker_started = True
        # Resume job yang terputus saat aplikasi restart
        rows = db.all_("SELECT id FROM publishing_jobs WHERE status IN ('pending','running','retry_wait')")
        for r in rows:
            if db.one("SELECT status FROM publishing_jobs WHERE id=?", (r["id"],))["status"] == "running":
                db.update("publishing_jobs", r["id"], {"status": "pending"})
            _pub_queue.put(r["id"])
        threading.Thread(target=_worker_loop, daemon=True, name="ac-pub-worker").start()


def list_publish_jobs() -> list[dict[str, Any]]:
    return db.all_(
        """SELECT pj.*, pa.account_label, c.hook_title
           FROM publishing_jobs pj
           LEFT JOIN publishing_accounts pa ON pa.id = pj.account_id
           LEFT JOIN clips c ON c.id = pj.clip_id
           ORDER BY pj.created_at DESC"""
    )


def cancel_publish_job(job_id: str) -> dict[str, Any]:
    job = db.one("SELECT * FROM publishing_jobs WHERE id=?", (job_id,))
    if not job:
        raise KeyError("Job publish tidak ditemukan")
    if job["status"] == "completed":
        raise ValueError("Job yang sudah selesai tidak dapat dibatalkan")
    db.update("publishing_jobs", job_id, {"status": "cancelled"})
    _log_job(job_id, "info", "Job dibatalkan oleh pengguna")
    return db.one("SELECT * FROM publishing_jobs WHERE id=?", (job_id,)) or {}


def retry_publish_job(job_id: str) -> dict[str, Any]:
    job = db.one("SELECT * FROM publishing_jobs WHERE id=?", (job_id,))
    if not job:
        raise KeyError("Job publish tidak ditemukan")
    db.update("publishing_jobs", job_id, {"status": "pending", "attempts": 0, "last_error": None})
    _log_job(job_id, "info", "Job dijadwalkan ulang secara manual")
    _pub_queue.put(job_id)
    return db.one("SELECT * FROM publishing_jobs WHERE id=?", (job_id,)) or {}


def list_job_logs(job_id: str) -> list[dict[str, Any]]:
    return db.all_("SELECT * FROM publishing_logs WHERE job_id=? ORDER BY created_at ASC", (job_id,))
