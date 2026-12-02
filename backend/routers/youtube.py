"""YouTube Data API v3 OAuth 2.0 & Resumable Auto-Upload router untuk AryoClip.

Kredensial OAuth (client_id, client_secret, access_token, refresh_token)
disimpan secara lokal di DATA/youtube_oauth.json dan tidak pernah diekspos
penuh ke frontend atau log.
"""
from __future__ import annotations

import html
import json
import secrets
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from typing import Literal
from urllib.parse import parse_qs, urlencode, urlparse

import httpx
from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

import config
import db
from logging_util import get_logger, redact_secrets

router = APIRouter(tags=["YouTube Upload"])
log = get_logger("aryoclip.youtube")

_OAUTH_SCOPE = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly"
_AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth"
_TOKEN_URL = "https://oauth2.googleapis.com/token"
_UPLOAD_URL = "https://www.googleapis.com/upload/youtube/v3/videos"
_THUMB_UPLOAD_URL = "https://www.googleapis.com/upload/youtube/v3/thumbnails/set"
_CHANNELS_URL = "https://www.googleapis.com/youtube/v3/channels"

_auth_lock = threading.Lock()
_pending_auth: dict[str, str | None] = {"state": None, "error": None}


def _cred_path() -> Path:
    return config.DATA / "youtube_oauth.json"


def _load_creds() -> dict:
    p = _cred_path()
    if not p.is_file():
        return {}
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}


def _save_creds(data: dict) -> None:
    p = _cred_path()
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(data, indent=2), encoding="utf-8")


def _mask(s: str) -> str:
    if not s:
        return ""
    return f"{s[:4]}…{s[-4:]}" if len(s) > 10 else "••••"


def _fetch_channel(access_token: str) -> dict:
    with httpx.Client(timeout=20) as client:
        r = client.get(
            _CHANNELS_URL,
            params={"part": "snippet", "mine": "true"},
            headers={"Authorization": f"Bearer {access_token}"},
        )
    if r.status_code != 200:
        return {}
    items = (r.json() or {}).get("items") or []
    if not items:
        return {}
    ch = items[0]
    return {
        "channel_id": ch.get("id") or "",
        "channel_title": ((ch.get("snippet") or {}).get("title") or "").strip(),
    }


def _refresh_access_token(creds: dict) -> str:
    rt = creds.get("refresh_token")
    cid = creds.get("client_id")
    csec = creds.get("client_secret")
    if not (rt and cid and csec):
        raise RuntimeError("Akun YouTube belum terhubung. Hubungkan di Pengaturan.")
    now = time.time()
    if creds.get("access_token") and float(creds.get("expires_at") or 0) > now + 60:
        return creds["access_token"]
    with httpx.Client(timeout=20) as client:
        r = client.post(
            _TOKEN_URL,
            data={
                "client_id": cid,
                "client_secret": csec,
                "refresh_token": rt,
                "grant_type": "refresh_token",
            },
        )
    if r.status_code != 200:
        raise RuntimeError(f"Gagal memperbarui token YouTube (HTTP {r.status_code}). Hubungkan ulang akun.")
    tok = r.json()
    creds["access_token"] = tok["access_token"]
    creds["expires_at"] = now + float(tok.get("expires_in") or 3600)
    _save_creds(creds)
    return creds["access_token"]


@router.get("/youtube/status")
def youtube_status():
    c = _load_creds()
    configured = bool(c.get("client_id") and c.get("client_secret"))
    connected = bool(configured and c.get("refresh_token"))
    return {
        "configured": configured,
        "connected": connected,
        "client_id_masked": _mask(c.get("client_id") or ""),
        "channel_id": c.get("channel_id") or "",
        "channel_title": c.get("channel_title") or "",
        "auth_error": _pending_auth.get("error"),
    }


class YoutubeConfigIn(BaseModel):
    client_id: str
    client_secret: str


@router.post("/youtube/config")
def save_youtube_config(body: YoutubeConfigIn):
    cid = body.client_id.strip()
    csec = body.client_secret.strip()
    if not cid or not csec:
        raise HTTPException(400, "Client ID dan Client Secret wajib diisi")
    c = _load_creds()
    c["client_id"] = cid
    c["client_secret"] = csec
    _save_creds(c)
    return {"ok": True, "configured": True, "client_id_masked": _mask(cid)}


@router.post("/youtube/disconnect")
def disconnect_youtube():
    c = _load_creds()
    for k in ("access_token", "refresh_token", "expires_at", "channel_id", "channel_title"):
        c.pop(k, None)
    _save_creds(c)
    return {"ok": True, "connected": False}


@router.post("/youtube/auth/start")
def start_youtube_auth():
    c = _load_creds()
    if not (c.get("client_id") and c.get("client_secret")):
        raise HTTPException(400, "Isi Client ID dan Client Secret Google OAuth terlebih dahulu")

    state = secrets.token_urlsafe(24)
    _pending_auth["state"] = state
    _pending_auth["error"] = None

    class CallbackHandler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):  # noqa: A002
            return

        def do_GET(self):  # noqa: N802
            parsed = urlparse(self.path)
            if parsed.path != "/oauth2callback":
                self.send_response(404)
                self.end_headers()
                return
            qs = parse_qs(parsed.query)
            got_state = (qs.get("state") or [""])[0]
            code = (qs.get("code") or [""])[0]
            err = (qs.get("error") or [""])[0]
            if err or not code or not secrets.compare_digest(got_state, state):
                _pending_auth["error"] = err or "Otorisasi dibatalkan atau state tidak valid"
                msg = f"<h2>Gagal menghubungkan YouTube</h2><p>{html.escape(_pending_auth['error'] or '')}</p>"
                self.send_response(400)
            else:
                try:
                    redirect_uri = f"http://127.0.0.1:{self.server.server_port}/oauth2callback"
                    creds = _load_creds()
                    with httpx.Client(timeout=20) as client:
                        r = client.post(
                            _TOKEN_URL,
                            data={
                                "code": code,
                                "client_id": creds["client_id"],
                                "client_secret": creds["client_secret"],
                                "redirect_uri": redirect_uri,
                                "grant_type": "authorization_code",
                            },
                        )
                    if r.status_code != 200:
                        raise RuntimeError(f"HTTP {r.status_code}")
                    tok = r.json()
                    creds["access_token"] = tok["access_token"]
                    if tok.get("refresh_token"):
                        creds["refresh_token"] = tok["refresh_token"]
                    creds["expires_at"] = time.time() + float(tok.get("expires_in") or 3600)
                    ch = _fetch_channel(creds["access_token"])
                    creds.update(ch)
                    _save_creds(creds)
                    _pending_auth["error"] = None
                    msg = "<h2>YouTube berhasil terhubung ke AryoClip!</h2><p>Anda dapat menutup tab ini dan kembali ke AryoClip.</p>"
                    self.send_response(200)
                except Exception as exc:  # noqa: BLE001
                    _pending_auth["error"] = redact_secrets(str(exc))
                    msg = f"<h2>Gagal menukar token</h2><p>{html.escape(_pending_auth['error'])}</p>"
                    self.send_response(500)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(msg.encode("utf-8"))
            threading.Thread(target=self.server.shutdown, daemon=True).start()

    srv = HTTPServer(("127.0.0.1", 0), CallbackHandler)
    redirect_uri = f"http://127.0.0.1:{srv.server_port}/oauth2callback"

    def _serve():
        with _auth_lock:
            srv.timeout = 180
            srv.handle_request()
            srv.server_close()

    threading.Thread(target=_serve, daemon=True).start()

    auth_url = _AUTH_URL + "?" + urlencode({
        "client_id": c["client_id"],
        "redirect_uri": redirect_uri,
        "response_type": "code",
        "scope": _OAUTH_SCOPE,
        "access_type": "offline",
        "prompt": "consent",
        "state": state,
    })
    return {"auth_url": auth_url, "redirect_uri": redirect_uri}


def _upload_video_file(
    file_path: Path,
    access_token: str,
    title: str,
    description: str,
    tags: list[str],
    privacy_status: str,
    category_id: str,
    publish_at: str | None,
) -> dict:
    file_size = file_path.stat().st_size
    status_obj: dict = {"privacyStatus": privacy_status, "selfDeclaredMadeForKids": False}
    if publish_at and privacy_status == "private":
        status_obj["publishAt"] = publish_at
    meta = {
        "snippet": {
            "title": title[:100],
            "description": description[:5000],
            "tags": [t.strip()[:30] for t in tags if t and t.strip()][:25],
            "categoryId": category_id or "22",
        },
        "status": status_obj,
    }
    headers = {
        "Authorization": f"Bearer {access_token}",
        "Content-Type": "application/json; charset=UTF-8",
        "X-Upload-Content-Length": str(file_size),
        "X-Upload-Content-Type": "video/mp4",
    }
    with httpx.Client(timeout=120) as client:
        init_res = client.post(
            _UPLOAD_URL,
            params={"uploadType": "resumable", "part": "snippet,status"},
            headers=headers,
            json=meta,
        )
        if init_res.status_code not in (200, 201):
            raise RuntimeError(f"YouTube menolak inisialisasi upload (HTTP {init_res.status_code})")
        upload_uri = init_res.headers.get("Location")
        if not upload_uri:
            raise RuntimeError("Header Location untuk upload resumable tidak diterima")

        chunk_size = 4 * 1024 * 1024
        sent = 0
        with file_path.open("rb") as f:
            while sent < file_size:
                chunk = f.read(chunk_size)
                end = sent + len(chunk) - 1
                put_res = client.put(
                    upload_uri,
                    headers={
                        "Content-Length": str(len(chunk)),
                        "Content-Range": f"bytes {sent}-{end}/{file_size}",
                        "Content-Type": "video/mp4",
                    },
                    content=chunk,
                )
                sent += len(chunk)
                if put_res.status_code in (200, 201):
                    return put_res.json()
                if put_res.status_code != 308:
                    raise RuntimeError(f"Upload gagal pada byte {sent} (HTTP {put_res.status_code})")
    raise RuntimeError("Upload selesai tanpa konfirmasi ID video dari YouTube")


class ThumbnailIn(BaseModel):
    timestamp_s: float | None = None
    text: str | None = None
    with_text: bool = True
    aspect: Literal["16:9", "9:16"] = "16:9"


def _generate_thumbnail_for_clip(
    clip_id: str,
    timestamp_s: float | None = None,
    text: str | None = None,
    with_text: bool = True,
    aspect: str = "16:9",
) -> Path:
    from thumbnail import generate_clip_thumbnail  # noqa: PLC0415

    row = db.one(
        """SELECT c.*, s.source_path, s.output_dir
           FROM clips c JOIN sessions s ON s.id = c.session_id
           WHERE c.id=?""",
        (clip_id,),
    )
    if not row:
        raise HTTPException(404, "Klip tidak ditemukan")

    clip_out = Path(row.get("output_path") or "")
    src_path = Path(row.get("source_path") or "")
    if clip_out.is_file():
        video_path = clip_out
        dur = max(0.5, float(row["end_s"]) - float(row["start_s"]))
        ts = float(timestamp_s) if timestamp_s is not None else min(1.5, dur / 2.0)
    elif src_path.is_file():
        video_path = src_path
        mid = (float(row["start_s"]) + float(row["end_s"])) / 2.0
        ts = float(timestamp_s) if timestamp_s is not None else float(row.get("peak_s") or mid)
    else:
        raise HTTPException(404, "File video klip/sumber tidak tersedia")

    out_dir = Path(row.get("output_dir") or video_path.parent)
    tag = "916" if aspect == "9:16" else "169"
    thumb_out = out_dir / f"thumb_{row['rank']:02d}_{tag}.jpg"
    title_text = text if text is not None else (row.get("hook_title") or "")
    try:
        generate_clip_thumbnail(
            video_path,
            thumb_out,
            timestamp_s=ts,
            text=title_text,
            aspect=aspect,
            with_text=with_text,
        )
    except Exception as exc:  # noqa: BLE001
        raise HTTPException(500, f"Gagal membuat thumbnail: {exc}") from None

    db.conn().execute(
        "UPDATE clips SET thumb_path=?, updated_at=? WHERE id=?",
        (str(thumb_out), db.now(), clip_id),
    )
    db.conn().commit()
    return thumb_out


@router.post("/clips/{cid}/thumbnail")
def create_clip_thumbnail(cid: str, body: ThumbnailIn):
    thumb_out = _generate_thumbnail_for_clip(
        cid,
        timestamp_s=body.timestamp_s,
        text=body.text,
        with_text=body.with_text,
        aspect=body.aspect,
    )
    return {"clip_id": cid, "thumb_path": str(thumb_out), "url": f"/clips/{cid}/thumb"}


def _upload_thumbnail(video_id: str, thumb_path: Path, access_token: str) -> None:
    data = thumb_path.read_bytes()
    with httpx.Client(timeout=60) as client:
        r = client.post(
            _THUMB_UPLOAD_URL,
            params={"videoId": video_id},
            headers={
                "Authorization": f"Bearer {access_token}",
                "Content-Type": "image/jpeg",
            },
            content=data,
        )
    if r.status_code not in (200, 201):
        raise RuntimeError(f"YouTube menolak thumbnail (HTTP {r.status_code})")


class YoutubeUploadIn(BaseModel):
    clip_id: str
    title: str | None = None
    description: str | None = None
    tags: list[str] | None = None
    privacy_status: Literal["private", "unlisted", "public"] = "private"
    category_id: str = "22"
    publish_at: str | None = None
    upload_thumbnail: bool = True
    auto_generate_thumbnail: bool = False


@router.post("/youtube/upload")
def upload_clip_to_youtube(body: YoutubeUploadIn):
    clip = db.one("SELECT * FROM clips WHERE id=?", (body.clip_id,))
    if not clip:
        raise HTTPException(404, "Klip tidak ditemukan")

    out_path = Path(clip.get("output_path") or "")
    if not out_path.is_file():
        job = db.one(
            """SELECT j.output FROM export_jobs j
               JOIN export_revisions r ON r.id = j.revision
               WHERE r.clip_id=? AND j.status='done'
               ORDER BY j.rowid DESC LIMIT 1""",
            (body.clip_id,),
        )
        if job and job.get("output"):
            out_path = Path(job["output"])
    if not out_path.is_file():
        raise HTTPException(400, "File video hasil render belum tersedia untuk klip ini")

    creds = _load_creds()
    try:
        access_token = _refresh_access_token(creds)
    except RuntimeError as exc:
        raise HTTPException(400, str(exc)) from None

    default_title = clip.get("hook_title") or "AryoClip Video"
    if clip.get("format") in ("face916", "gaming916", "blurbg916") and "#shorts" not in default_title.lower():
        default_title = f"{default_title[:90]} #Shorts"
    title = (body.title or default_title).strip()[:100]
    desc = (body.description if body.description is not None else (clip.get("social_caption") or "")).strip()
    tags = body.tags or ["AryoClip", "Shorts"]

    thumb_path = Path(clip.get("thumb_path") or "")
    if body.auto_generate_thumbnail or (body.upload_thumbnail and not thumb_path.is_file()):
        try:
            thumb_path = _generate_thumbnail_for_clip(
                body.clip_id,
                text=clip.get("hook_title") or title,
                with_text=True,
                aspect="16:9",
            )
        except HTTPException:
            thumb_path = Path("")

    uid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO youtube_uploads (id, clip_id, title, privacy_status, status, created_at)
           VALUES (?,?,?,?,?,?)""",
        (uid, body.clip_id, title, body.privacy_status, "uploading", now),
    )
    conn.commit()

    try:
        res = _upload_video_file(
            out_path,
            access_token,
            title=title,
            description=desc,
            tags=tags,
            privacy_status=body.privacy_status,
            category_id=body.category_id,
            publish_at=body.publish_at,
        )
        vid = str(res.get("id") or "")
        url = f"https://youtu.be/{vid}" if vid else ""
        conn.execute(
            "UPDATE youtube_uploads SET video_id=?, url=?, status='done' WHERE id=?",
            (vid, url, uid),
        )
        conn.commit()

        thumbnail_set = False
        thumbnail_error = None
        if body.upload_thumbnail and vid and thumb_path.is_file():
            try:
                _upload_thumbnail(vid, thumb_path, access_token)
                thumbnail_set = True
            except Exception as tex:  # noqa: BLE001
                thumbnail_error = redact_secrets(str(tex))
                log.warning("YouTube thumbnail upload skipped for %s: %s", vid, thumbnail_error)

        return {
            "id": uid,
            "video_id": vid,
            "url": url,
            "status": "done",
            "title": title,
            "thumbnail_set": thumbnail_set,
            "thumbnail_error": thumbnail_error,
        }
    except Exception as exc:  # noqa: BLE001
        err = redact_secrets(str(exc))
        log.error("YouTube upload failed for clip %s: %s", body.clip_id, err)
        conn.execute(
            "UPDATE youtube_uploads SET status='failed', error=? WHERE id=?",
            (err, uid),
        )
        conn.commit()
        raise HTTPException(502, f"Upload YouTube gagal: {err}") from None


@router.get("/youtube/uploads")
def list_youtube_uploads(clip_id: str | None = None):
    conn = db.conn()
    if clip_id:
        rows = [
            dict(r)
            for r in conn.execute(
                "SELECT * FROM youtube_uploads WHERE clip_id=? ORDER BY created_at DESC LIMIT 20",
                (clip_id,),
            ).fetchall()
        ]
    else:
        rows = [
            dict(r)
            for r in conn.execute(
                "SELECT * FROM youtube_uploads ORDER BY created_at DESC LIMIT 30"
            ).fetchall()
        ]
    return {"uploads": rows}


_VIDEOS_URL = "https://www.googleapis.com/youtube/v3/videos"


def _fetch_video_stats(video_ids: list[str], access_token: str) -> list[dict]:
    if not video_ids:
        return []
    with httpx.Client(timeout=20) as client:
        r = client.get(
            _VIDEOS_URL,
            params={"part": "statistics,snippet", "id": ",".join(video_ids[:50])},
            headers={"Authorization": f"Bearer {access_token}"},
        )
    if r.status_code != 200:
        raise RuntimeError(f"YouTube Analytics API error (HTTP {r.status_code})")
    return list((r.json() or {}).get("items") or [])


@router.get("/youtube/analytics")
def youtube_analytics():
    creds = _load_creds()
    if not (creds.get("client_id") and creds.get("client_secret") and creds.get("refresh_token")):
        return {
            "connected": False,
            "total_views": 0,
            "total_likes": 0,
            "total_comments": 0,
            "videos": [],
        }

    rows = [
        dict(r)
        for r in db.conn().execute(
            """SELECT DISTINCT video_id, title, url, created_at
               FROM youtube_uploads
               WHERE status='done' AND video_id IS NOT NULL AND video_id != ''
               ORDER BY created_at DESC LIMIT 25"""
        ).fetchall()
    ]
    if not rows:
        return {
            "connected": True,
            "total_views": 0,
            "total_likes": 0,
            "total_comments": 0,
            "videos": [],
        }

    try:
        token = _refresh_access_token(creds)
        items = _fetch_video_stats([r["video_id"] for r in rows], token)
    except Exception as exc:  # noqa: BLE001
        return {
            "connected": True,
            "error": redact_secrets(str(exc)),
            "total_views": 0,
            "total_likes": 0,
            "total_comments": 0,
            "videos": [],
        }

    stats_by_id = {str(it.get("id")): it for it in items}
    videos = []
    tot_v = tot_l = tot_c = 0
    for r in rows:
        vid = r["video_id"]
        it = stats_by_id.get(vid) or {}
        st = it.get("statistics") or {}
        views = int(st.get("viewCount") or 0)
        likes = int(st.get("likeCount") or 0)
        comments = int(st.get("commentCount") or 0)
        tot_v += views
        tot_l += likes
        tot_c += comments
        videos.append(
            {
                "video_id": vid,
                "title": ((it.get("snippet") or {}).get("title") or r["title"]),
                "url": r["url"] or f"https://youtu.be/{vid}",
                "views": views,
                "likes": likes,
                "comments": comments,
            }
        )
    videos.sort(key=lambda x: x["views"], reverse=True)
    return {
        "connected": True,
        "total_views": tot_v,
        "total_likes": tot_l,
        "total_comments": tot_c,
        "videos": videos,
    }
