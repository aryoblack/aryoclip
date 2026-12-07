"""YouTube Data API v3 OAuth 2.0 (Multi-Akun) & Resumable Auto-Upload router untuk AryoClip.

Kredensial OAuth (client_id, client_secret, serta daftar accounts dengan
access_token & refresh_token) disimpan secara lokal di DATA/youtube_oauth.json
dan tidak pernah diekspos penuh ke frontend atau log.
"""
from __future__ import annotations

import html
import json
import re
import secrets
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Literal
from urllib.parse import parse_qs, urlencode, urlparse

import httpx
from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field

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
_VIDEOS_URL = "https://www.googleapis.com/youtube/v3/videos"

_auth_lock = threading.Lock()
_pending_auth: dict[str, str | None] = {"state": None, "error": None}


def _wm_dir() -> Path:
    d = config.DATA / "channel_watermarks"
    d.mkdir(parents=True, exist_ok=True)
    return d


def _safe_acc_id(account_id: str) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9_.-]+", "_", (account_id or "").strip())
    return cleaned or "default"


def _channel_wm_image_path(account_id: str) -> Path:
    return _wm_dir() / f"{_safe_acc_id(account_id)}.png"


def _load_all_channel_watermarks() -> dict[str, dict]:
    row = db.one("SELECT value FROM settings WHERE key='youtube_channel_watermarks'")
    if not row:
        return {}
    try:
        data = json.loads(row["value"] or "{}")
        return data if isinstance(data, dict) else {}
    except Exception:  # noqa: BLE001
        return {}


def _save_all_channel_watermarks(mapping: dict[str, dict]) -> None:
    conn = db.conn()
    conn.execute(
        """INSERT INTO settings (key, value, updated_at) VALUES (?, ?, ?)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at""",
        ("youtube_channel_watermarks", json.dumps(mapping), db.now()),
    )
    conn.commit()


def _default_channel_wm() -> dict:
    return {"mode": "inherit", "text": "", "position": "tr", "opacity": 0.85, "size": 0.18}


def _get_channel_watermark(account_id: str) -> dict:
    all_wm = _load_all_channel_watermarks()
    raw = all_wm.get(account_id) or {}
    wm = {**_default_channel_wm(), **{k: v for k, v in raw.items() if k in _default_channel_wm()}}
    wm["has_image"] = _channel_wm_image_path(account_id).is_file()
    return wm


def _delete_channel_watermark(account_id: str) -> None:
    all_wm = _load_all_channel_watermarks()
    if account_id in all_wm:
        all_wm.pop(account_id, None)
        _save_all_channel_watermarks(all_wm)
    img = _channel_wm_image_path(account_id)
    if img.is_file():
        img.unlink(missing_ok=True)


def _cred_path() -> Path:
    return config.DATA / "youtube_oauth.json"


def _normalize_creds(data: dict) -> dict:
    if not isinstance(data, dict):
        return {"accounts": []}
    accounts = list(data.get("accounts") or [])
    # Migrasi otomatis dari format 1-akun lama ke daftar accounts
    if not accounts and data.get("refresh_token"):
        acc_id = data.get("channel_id") or "default"
        accounts.append({
            "id": acc_id,
            "channel_id": data.get("channel_id") or "",
            "channel_title": data.get("channel_title") or "YouTube Channel",
            "access_token": data.get("access_token") or "",
            "refresh_token": data.get("refresh_token") or "",
            "expires_at": float(data.get("expires_at") or 0),
        })
        data["active_account_id"] = acc_id
    for k in ("access_token", "refresh_token", "expires_at", "channel_id", "channel_title"):
        data.pop(k, None)
    data["accounts"] = accounts
    if accounts and not any(a.get("id") == data.get("active_account_id") for a in accounts):
        data["active_account_id"] = accounts[0]["id"]
    elif not accounts:
        data["active_account_id"] = None
    return data


def _load_creds() -> dict:
    p = _cred_path()
    if not p.is_file():
        return {"accounts": [], "active_account_id": None}
    try:
        return _normalize_creds(json.loads(p.read_text(encoding="utf-8")))
    except (OSError, json.JSONDecodeError):
        return {"accounts": [], "active_account_id": None}


def _save_creds(data: dict) -> None:
    norm = _normalize_creds(dict(data))
    p = _cred_path()
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(norm, indent=2), encoding="utf-8")


def _get_account(creds: dict, account_id: str | None = None) -> dict | None:
    accounts = creds.get("accounts") or []
    if not accounts:
        return None
    target_id = account_id or creds.get("active_account_id")
    if target_id:
        for a in accounts:
            if a.get("id") == target_id or a.get("channel_id") == target_id:
                return a
    return accounts[0]


def _upsert_account(creds: dict, tok: dict, ch: dict) -> dict:
    accounts = list(creds.get("accounts") or [])
    ch_id = (ch.get("channel_id") or "").strip()
    ch_title = (ch.get("channel_title") or "").strip() or "YouTube Channel"
    now = time.time()
    existing = next((a for a in accounts if ch_id and a.get("channel_id") == ch_id), None)
    if existing:
        existing["channel_title"] = ch_title
        existing["access_token"] = tok.get("access_token") or existing.get("access_token") or ""
        if tok.get("refresh_token"):
            existing["refresh_token"] = tok["refresh_token"]
        existing["expires_at"] = now + float(tok.get("expires_in") or 3600)
        acc = existing
    else:
        acc_id = ch_id or db.new_id()[:8]
        acc = {
            "id": acc_id,
            "channel_id": ch_id,
            "channel_title": ch_title,
            "access_token": tok.get("access_token") or "",
            "refresh_token": tok.get("refresh_token") or "",
            "expires_at": now + float(tok.get("expires_in") or 3600),
        }
        accounts.append(acc)
    creds["accounts"] = accounts
    creds["active_account_id"] = acc["id"]
    return acc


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


def _refresh_access_token(creds: dict, account_id: str | None = None) -> str:
    acc = _get_account(creds, account_id)
    cid = creds.get("client_id")
    csec = creds.get("client_secret")
    if not (acc and acc.get("refresh_token") and cid and csec):
        raise RuntimeError("Akun YouTube belum terhubung. Hubungkan di Pengaturan.")
    now = time.time()
    if acc.get("access_token") and float(acc.get("expires_at") or 0) > now + 60:
        return acc["access_token"]
    with httpx.Client(timeout=20) as client:
        r = client.post(
            _TOKEN_URL,
            data={
                "client_id": cid,
                "client_secret": csec,
                "refresh_token": acc["refresh_token"],
                "grant_type": "refresh_token",
            },
        )
    if r.status_code != 200:
        raise RuntimeError(f"Gagal memperbarui token YouTube (HTTP {r.status_code}). Hubungkan ulang akun.")
    tok = r.json()
    acc["access_token"] = tok["access_token"]
    acc["expires_at"] = now + float(tok.get("expires_in") or 3600)
    _save_creds(creds)
    return acc["access_token"]


@router.get("/youtube/status")
def youtube_status():
    c = _load_creds()
    configured = bool(c.get("client_id") and c.get("client_secret"))
    accounts = [a for a in (c.get("accounts") or []) if a.get("refresh_token")]
    active = _get_account(c)
    connected = bool(configured and accounts)
    return {
        "configured": configured,
        "connected": connected,
        "client_id_masked": _mask(c.get("client_id") or ""),
        "active_account_id": active.get("id") if active else None,
        "channel_id": active.get("channel_id") if active else "",
        "channel_title": active.get("channel_title") if active else "",
        "accounts": [
            {
                "id": a.get("id"),
                "channel_id": a.get("channel_id") or "",
                "channel_title": a.get("channel_title") or "YouTube Channel",
                "active": bool(active and a.get("id") == active.get("id")),
                "watermark": _get_channel_watermark(str(a.get("id") or "")),
            }
            for a in accounts
        ],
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


@router.post("/youtube/accounts/{account_id}/activate")
def activate_youtube_account(account_id: str):
    c = _load_creds()
    acc = _get_account(c, account_id)
    if not acc or acc.get("id") != account_id:
        raise HTTPException(404, "Akun YouTube tidak ditemukan")
    c["active_account_id"] = account_id
    _save_creds(c)
    return {"ok": True, "active_account_id": account_id, "channel_title": acc.get("channel_title")}


@router.delete("/youtube/accounts/{account_id}")
def remove_youtube_account(account_id: str):
    c = _load_creds()
    accounts = list(c.get("accounts") or [])
    kept = [a for a in accounts if a.get("id") != account_id]
    if len(kept) == len(accounts):
        raise HTTPException(404, "Akun YouTube tidak ditemukan")
    c["accounts"] = kept
    if c.get("active_account_id") == account_id:
        c["active_account_id"] = kept[0]["id"] if kept else None
    _save_creds(c)
    _delete_channel_watermark(account_id)
    return {"ok": True, "accounts_count": len(kept), "active_account_id": c.get("active_account_id")}


class ChannelWatermarkIn(BaseModel):
    mode: Literal["inherit", "off", "text", "image"] = "inherit"
    text: str = ""
    position: Literal["tl", "tr", "bl", "br"] = "tr"
    opacity: float = Field(0.85, ge=0.05, le=1.0)
    size: float = Field(0.18, ge=0.06, le=0.50)


class ChannelWatermarkPathIn(BaseModel):
    path: str


@router.get("/youtube/accounts/{account_id}/watermark")
def get_channel_watermark(account_id: str):
    c = _load_creds()
    acc = _get_account(c, account_id)
    if not acc or acc.get("id") != account_id:
        raise HTTPException(404, "Akun YouTube tidak ditemukan")
    return {"account_id": account_id, "watermark": _get_channel_watermark(account_id)}


@router.put("/youtube/accounts/{account_id}/watermark")
def put_channel_watermark(account_id: str, body: ChannelWatermarkIn):
    c = _load_creds()
    acc = _get_account(c, account_id)
    if not acc or acc.get("id") != account_id:
        raise HTTPException(404, "Akun YouTube tidak ditemukan")
    if body.mode == "text" and not body.text.strip():
        raise HTTPException(400, "Teks watermark channel wajib diisi")
    if body.mode == "image" and not _channel_wm_image_path(account_id).is_file():
        raise HTTPException(400, "Pilih gambar logo watermark untuk channel ini terlebih dahulu")
    all_wm = _load_all_channel_watermarks()
    all_wm[account_id] = {
        "mode": body.mode,
        "text": body.text.strip()[:80],
        "position": body.position,
        "opacity": float(body.opacity),
        "size": float(body.size),
    }
    _save_all_channel_watermarks(all_wm)
    return {"ok": True, "account_id": account_id, "watermark": _get_channel_watermark(account_id)}


@router.put("/youtube/accounts/{account_id}/watermark-image")
def put_channel_watermark_image(account_id: str, body: ChannelWatermarkPathIn):
    c = _load_creds()
    acc = _get_account(c, account_id)
    if not acc or acc.get("id") != account_id:
        raise HTTPException(404, "Akun YouTube tidak ditemukan")
    src = Path(body.path.strip()).expanduser()
    if not src.is_file():
        raise HTTPException(404, "File gambar watermark tidak ditemukan")
    dst = _channel_wm_image_path(account_id)
    with TemporaryDirectory(dir=dst.parent) as tmpdir:
        logo = Path(tmpdir) / "wm.png"
        proc = subprocess.run(
            [
                str(config.FFMPEG),
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-i",
                str(src),
                "-frames:v",
                "1",
                "-vf",
                "scale='min(1200,iw)':-2",
                str(logo),
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )
        if proc.returncode != 0 or not logo.is_file():
            raise HTTPException(400, f"Gambar tidak bisa dibaca: {proc.stderr[-200:]}")
        logo.replace(dst)
    return {"ok": True, "account_id": account_id, "has_image": True}


@router.get("/youtube/accounts/{account_id}/watermark-image")
def get_channel_watermark_image(account_id: str):
    img = _channel_wm_image_path(account_id)
    if not img.is_file():
        raise HTTPException(404, "Belum ada gambar watermark untuk channel ini")
    return FileResponse(img, media_type="image/png")


@router.post("/youtube/disconnect")
def disconnect_youtube():
    c = _load_creds()
    c["accounts"] = []
    c["active_account_id"] = None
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
                    ch = _fetch_channel(tok["access_token"])
                    acc = _upsert_account(creds, tok, ch)
                    _save_creds(creds)
                    _pending_auth["error"] = None
                    ch_name = html.escape(acc.get("channel_title") or "YouTube")
                    msg = f"<h2>Channel {ch_name} berhasil ditambahkan ke AryoClip!</h2><p>Anda dapat menutup tab ini dan kembali ke AryoClip.</p>"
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
        "prompt": "select_account consent",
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
    aspect: Literal["auto", "16:9", "9:16", "1:1", "4:5"] = "auto"


def _generate_thumbnail_for_clip(
    clip_id: str,
    timestamp_s: float | None = None,
    text: str | None = None,
    with_text: bool = True,
    aspect: str = "auto",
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
    if aspect == "auto":
        tag = "916" if str(row.get("format") or "").endswith("916") else "auto"
    else:
        tag = aspect.replace(":", "")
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
    mime = "image/png" if thumb_path.suffix.lower() == ".png" else "image/jpeg"
    with httpx.Client(timeout=60) as client:
        r = client.post(
            _THUMB_UPLOAD_URL,
            params={"videoId": video_id, "uploadType": "media"},
            headers={
                "Authorization": f"Bearer {access_token}",
                "Content-Type": mime,
            },
            content=data,
        )
    if r.status_code not in (200, 201):
        detail = ""
        try:
            err_json = r.json()
            detail = str((err_json.get("error") or {}).get("message") or r.text[:200])
        except Exception:  # noqa: BLE001
            detail = r.text[:200]
        raise RuntimeError(f"YouTube menolak thumbnail (HTTP {r.status_code}): {detail}".strip())


def _probe_video_wh(video_path: Path) -> tuple[int, int]:
    try:
        proc = subprocess.run(
            [
                str(config.FFPROBE),
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=s=x:p=0",
                str(video_path),
            ],
            capture_output=True,
            text=True,
            timeout=15,
        )
        if proc.returncode == 0 and proc.stdout.strip():
            w_s, h_s = proc.stdout.strip().splitlines()[0].split("x", 1)
            return max(2, int(w_s)), max(2, int(h_s))
    except Exception:  # noqa: BLE001
        pass
    return (1080, 1920)


def _apply_channel_watermark(video_path: Path, out_mp4: Path, wm: dict, account_id: str) -> Path:
    mode = wm.get("mode") or "inherit"
    if mode not in ("text", "image"):
        return video_path

    vw, _vh = _probe_video_wh(video_path)
    margin = max(16, int(vw * 0.03))
    pos = wm.get("position") or "tr"
    op = max(0.05, min(1.0, float(wm.get("opacity") or 0.85)))
    size = max(0.06, min(0.50, float(wm.get("size") or 0.18)))

    if mode == "image":
        wm_img = _channel_wm_image_path(account_id)
        if not wm_img.is_file():
            return video_path
        ww = max(24, (int(vw * size) // 2) * 2)
        xy = {
            "tl": f"{margin}:{margin}",
            "tr": f"W-w-{margin}:{margin}",
            "bl": f"{margin}:H-h-{margin}",
            "br": f"W-w-{margin}:H-h-{margin}",
        }.get(pos, f"W-w-{margin}:{margin}")
        fc = f"[1:v]scale={ww}:-2,format=rgba,colorchannelmixer=aa={op:.3f}[wm];[0:v][wm]overlay={xy}[v]"
        cmd = [
            str(config.FFMPEG),
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            str(video_path),
            "-i",
            str(wm_img),
            "-filter_complex",
            fc,
            "-map",
            "[v]",
            "-map",
            "0:a?",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-c:a",
            "copy",
            str(out_mp4),
        ]
    else:
        raw_txt = (wm.get("text") or "").strip()
        if not raw_txt:
            return video_path
        esc = raw_txt.replace("\\", "\\\\").replace(":", "\\:").replace("'", "\\'").replace("%", "\\%")
        fsize = max(18, int(vw * 0.042 * (size / 0.18)))
        font_arg = ""
        for fname in ("Poppins-SemiBold.ttf", "Anton-Regular.ttf", "BebasNeue-Regular.ttf"):
            fp = config.FONTS / fname
            if fp.is_file():
                f_str = str(fp.resolve()).replace("\\", "/").replace(":", "\\:").replace("'", "\\'")
                font_arg = f"fontfile='{f_str}':"
                break
        xy = {
            "tl": f"x={margin}:y={margin}",
            "tr": f"x=w-tw-{margin}:y={margin}",
            "bl": f"x={margin}:y=h-th-{margin}",
            "br": f"x=w-tw-{margin}:y=h-th-{margin}",
        }.get(pos, f"x=w-tw-{margin}:y={margin}")
        vf = (
            f"drawtext={font_arg}text='{esc}':fontsize={fsize}:"
            f"fontcolor=white@{op:.2f}:borderw=2:bordercolor=black@{min(1.0, op * 0.85):.2f}:{xy}"
        )
        cmd = [
            str(config.FFMPEG),
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            str(video_path),
            "-vf",
            vf,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-c:a",
            "copy",
            str(out_mp4),
        ]

    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
    if proc.returncode != 0 or not out_mp4.is_file():
        raise RuntimeError(f"Gagal memasang watermark channel: {proc.stderr[-200:]}")
    return out_mp4


class YoutubeUploadIn(BaseModel):
    clip_id: str
    account_id: str | None = None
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
        access_token = _refresh_access_token(creds, body.account_id)
    except RuntimeError as exc:
        raise HTTPException(400, str(exc)) from None
    target_acc = _get_account(creds, body.account_id)
    target_acc_id = str((target_acc or {}).get("id") or "")
    target_ch_id = str((target_acc or {}).get("channel_id") or "")
    target_ch_title = str((target_acc or {}).get("channel_title") or "")
    channel_wm = _get_channel_watermark(target_acc_id) if target_acc_id else _default_channel_wm()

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
                aspect="auto",
            )
        except HTTPException:
            thumb_path = Path("")

    uid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO youtube_uploads (id, clip_id, title, privacy_status, status, account_id, channel_id, channel_title, created_at)
           VALUES (?,?,?,?,?,?,?,?,?)""",
        (uid, body.clip_id, title, body.privacy_status, "uploading", target_acc_id, target_ch_id, target_ch_title, now),
    )
    conn.commit()

    try:
        watermark_applied = False
        with TemporaryDirectory(prefix="aryoclip-ytwm-") as tmpdir:
            upload_path = out_path
            if channel_wm.get("mode") in ("text", "image"):
                upload_path = _apply_channel_watermark(
                    out_path,
                    Path(tmpdir) / out_path.name,
                    channel_wm,
                    target_acc_id,
                )
                watermark_applied = upload_path != out_path
            res = _upload_video_file(
                upload_path,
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
            "watermark_applied": watermark_applied,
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
def youtube_analytics(account_id: str | None = None):
    creds = _load_creds()
    filter_acc_id = (account_id or "").strip() or None
    if filter_acc_id == "all":
        filter_acc_id = None
    acc = _get_account(creds, filter_acc_id)
    all_accounts = [a for a in (creds.get("accounts") or []) if a.get("refresh_token")]
    if not (creds.get("client_id") and creds.get("client_secret") and acc and acc.get("refresh_token")):
        return {
            "connected": False,
            "total_views": 0,
            "total_likes": 0,
            "total_comments": 0,
            "accounts": [],
            "videos": [],
        }

    accounts_meta = [
        {
            "id": a.get("id"),
            "channel_id": a.get("channel_id") or "",
            "channel_title": a.get("channel_title") or "YouTube Channel",
            "active": bool(a.get("id") == creds.get("active_account_id")),
        }
        for a in all_accounts
    ]

    rows = [
        dict(r)
        for r in db.conn().execute(
            """SELECT DISTINCT video_id, title, url, account_id, channel_id, channel_title, created_at
               FROM youtube_uploads
               WHERE status='done' AND video_id IS NOT NULL AND video_id != ''
               ORDER BY created_at DESC LIMIT 50"""
        ).fetchall()
    ]
    if not rows:
        return {
            "connected": True,
            "total_views": 0,
            "total_likes": 0,
            "total_comments": 0,
            "accounts": accounts_meta,
            "videos": [],
        }

    stats_by_id: dict[str, dict] = {}
    api_error: str | None = None
    vid_list = [r["video_id"] for r in rows]
    accounts_to_try = [acc] if filter_acc_id else [
        a for a in ([acc] + [x for x in all_accounts if x.get("id") != acc.get("id")])
        if a
    ]
    for a in accounts_to_try:
        missing = [vid for vid in vid_list if vid not in stats_by_id]
        if not missing:
            break
        try:
            token = _refresh_access_token(creds, a.get("id"))
            for it in _fetch_video_stats(missing, token):
                stats_by_id[str(it.get("id"))] = it
        except Exception as exc:  # noqa: BLE001
            if api_error is None:
                api_error = redact_secrets(str(exc))

    filter_ch_id = str(acc.get("channel_id") or "") if filter_acc_id else ""
    videos = []
    tot_v = tot_l = tot_c = 0
    for r in rows:
        vid = r["video_id"]
        it = stats_by_id.get(vid) or {}
        snip = it.get("snippet") or {}
        st = it.get("statistics") or {}
        v_acc_id = str(r.get("account_id") or "")
        v_ch_id = str(snip.get("channelId") or r.get("channel_id") or "")
        v_ch_title = str(snip.get("channelTitle") or r.get("channel_title") or "")

        if filter_acc_id:
            matches_acc = (v_acc_id and v_acc_id == filter_acc_id)
            matches_ch = (filter_ch_id and v_ch_id and v_ch_id == filter_ch_id)
            if not (matches_acc or matches_ch):
                continue

        views = int(st.get("viewCount") or 0)
        likes = int(st.get("likeCount") or 0)
        comments = int(st.get("commentCount") or 0)
        tot_v += views
        tot_l += likes
        tot_c += comments
        videos.append(
            {
                "video_id": vid,
                "title": (snip.get("title") or r["title"]),
                "url": r["url"] or f"https://youtu.be/{vid}",
                "account_id": v_acc_id,
                "channel_id": v_ch_id,
                "channel_title": v_ch_title,
                "views": views,
                "likes": likes,
                "comments": comments,
                "created_at": r["created_at"],
            }
        )
    # Pertahankan urutan upload terbaru (created_at DESC) agar video yang baru diupload selalu muncul di atas
    out = {
        "connected": True,
        "total_views": tot_v,
        "total_likes": tot_l,
        "total_comments": tot_c,
        "accounts": accounts_meta,
        "videos": videos,
    }
    if api_error and not stats_by_id:
        out["error"] = api_error
    return out
