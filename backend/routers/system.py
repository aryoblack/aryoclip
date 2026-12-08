"""Endpoint sistem, health check, selftest, dan update engine/app."""
import platform
import sys

from fastapi import APIRouter, HTTPException

import config
import pipeline
import ytdlp_update
from config import DENO, FFMPEG, YUNET
from server_util import first_line, run

router = APIRouter(tags=["System"])

VERSION = config.SHELL_VERSION or "1.6.7"


@router.get("/health")
def health():
    ok_ff, ff = run([FFMPEG, "-hide_banner", "-version"])
    ok_dn, dn = run([DENO, "--version"])
    try:
        import yt_dlp.version as ytv
        ytdlp = ytv.__version__
    except Exception as e:  # noqa: BLE001
        ytdlp = f"error: {e}"
    try:
        import cv2
        opencv = cv2.__version__
    except Exception as e:  # noqa: BLE001
        opencv = f"error: {e}"
    return {
        "app": VERSION,
        "python": sys.version.split()[0],
        "platform": platform.platform(),
        "engine_dir": str(config.ENGINE),
        "output_dir": str(pipeline.output_root()),
        "ffmpeg": first_line(ff) if ok_ff else f"error: {first_line(ff)}",
        "deno": first_line(dn) if ok_dn else f"error: {first_line(dn)}",
        "yt_dlp": ytdlp,
        "opencv": opencv,
        "yunet_model": YUNET.exists(),
    }


@router.post("/selftest")
def selftest_route():
    import selftest
    return selftest.selftest()


@router.get("/engine/ytdlp")
def ytdlp_status():
    try:
        latest, _ = ytdlp_update.check_latest()
    except Exception:  # noqa: BLE001
        latest = None
    return {"active": ytdlp_update.active_version(), "latest": latest}


@router.post("/engine/update-ytdlp")
def ytdlp_do_update():
    try:
        return ytdlp_update.update()
    except Exception as e:  # noqa: BLE001
        raise HTTPException(400, f"Update yt-dlp gagal: {e}") from None


@router.get("/engine/app-update")
def check_app_update():
    """Cek versi terbaru AryoClip & aset patch/installer dari GitHub Releases."""
    import app_update
    import httpx
    try:
        info = app_update.check(VERSION)
        info["download"] = app_update.status()
        return info
    except RuntimeError as e:
        raise HTTPException(503, str(e)) from None
    except httpx.HTTPError as e:
        raise HTTPException(502, f"Tidak bisa terhubung ke GitHub: {e}") from None


@router.post("/engine/app-update/download")
def start_app_update_download():
    import app_update
    import httpx
    try:
        return app_update.start_download(VERSION)
    except RuntimeError as e:
        raise HTTPException(400, str(e)) from None
    except httpx.HTTPError as e:
        raise HTTPException(502, f"Tidak bisa terhubung ke GitHub: {e}") from None


@router.get("/engine/app-update/status")
def app_update_status():
    import app_update
    return app_update.status()


@router.post("/engine/app-update/cancel")
def cancel_app_update():
    import app_update
    app_update.cancel()
    return app_update.status()
