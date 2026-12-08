"""AryoClip backend — entrypoint API lokal untuk UI Electron & Web.

Hanya listen di 127.0.0.1 (desktop). Setiap request wajib membawa token sesi
(header X-AryoClip-Token / X-Klipku-Token, atau query ?t= untuk tag <video>/<img>).
"""
import argparse
import os
import secrets
import sys
from pathlib import Path

# Pastikan folder backend yang dijalankan (termasuk folder hot-patch) selalu jadi prioritas pertama di sys.path
_BACKEND_DIR = str(Path(__file__).resolve().parent)
if sys.path[:1] != [_BACKEND_DIR]:
    sys.path.insert(0, _BACKEND_DIR)

from fastapi import FastAPI, Request  # noqa: E402
from fastapi.middleware.cors import CORSMiddleware  # noqa: E402
from fastapi.responses import JSONResponse  # noqa: E402

import config  # noqa: E402
import ytdlp_update  # noqa: E402

ytdlp_update.activate()  # harus sebelum yt_dlp di-import di mana pun

import db  # noqa: E402
import pipeline  # noqa: E402
import styles  # noqa: E402
from logging_util import get_logger, redact_secrets  # noqa: E402
from routers import audio as audio_router  # noqa: E402
from routers import autoclipper as autoclipper_router  # noqa: E402
from routers import clips as clips_router  # noqa: E402
from routers import dashboard as dashboard_router  # noqa: E402
from routers import discovery as discovery_router  # noqa: E402
from routers import narrate as narrate_router  # noqa: E402
from routers import quote_video as quote_video_router  # noqa: E402
from routers import sessions as sessions_router  # noqa: E402
from routers import settings as settings_router  # noqa: E402
from routers import styles as styles_router  # noqa: E402
from routers import system as system_router  # noqa: E402
from routers import voice_studio as voice_studio_router  # noqa: E402
from routers import watchlist as watchlist_router  # noqa: E402
from routers import youtube as youtube_router  # noqa: E402
from variants import router as export_router  # noqa: E402

# Re-export untuk kompatibilitas web.py & test existing
from routers.clips import (  # noqa: E402, F401
    PREVIEW_ANALYSIS_MAX_S,
    PREVIEW_ANALYSIS_MAX_SEGMENTS,
    PREVIEW_ANALYSIS_TIMEOUT_S,
    LayoutIn,
    _preview_analysis,
    _preview_slot,
    clip_layout,
    clip_words,
)
from routers.sessions import SessionIn, create_session  # noqa: E402, F401
from routers.settings import PathIn, put_bgm_audio, put_watermark_image  # noqa: E402, F401

VERSION = system_router.VERSION
TOKEN = config.TOKEN
log = get_logger("aryoclip.server")

app = FastAPI(
    title="AryoClip Backend",
    description="AryoClip — AI-Powered Video Clipping Studio by Aryo Coding",
    version=VERSION,
)
app.include_router(system_router.router)
app.include_router(settings_router.router)
app.include_router(sessions_router.router)
app.include_router(clips_router.router)
app.include_router(styles_router.router)
app.include_router(dashboard_router.router)
app.include_router(discovery_router.router)
app.include_router(youtube_router.router)
app.include_router(watchlist_router.router)
app.include_router(narrate_router.router)
app.include_router(voice_studio_router.router)
app.include_router(audio_router.router)
app.include_router(quote_video_router.router)
app.include_router(autoclipper_router.router)
app.include_router(export_router, tags=["Multi-Variant Exports"])

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["GET", "POST", "PATCH", "PUT", "DELETE", "OPTIONS"],
    allow_headers=["*"],
    expose_headers=["X-AryoClip-Provisional", "X-Klipku-Provisional"],
)


@app.middleware("http")
async def check_token(request: Request, call_next):
    if request.method != "OPTIONS" and TOKEN:
        got = (
            request.headers.get("X-AryoClip-Token")
            or request.headers.get("X-Klipku-Token")
            or request.query_params.get("t")
            or ""
        )
        if not secrets.compare_digest(got.encode("utf-8"), TOKEN.encode("utf-8")):
            return JSONResponse({"detail": "token salah"}, status_code=401)
    ct = (request.headers.get("content-type") or "").lower()
    cl = request.headers.get("content-length")
    if "application/json" in ct and cl and cl.isdigit():
        limit = 6 * 1024 * 1024 if request.url.path.endswith("/cookies") else 2 * 1024 * 1024
        if int(cl) > limit:
            return JSONResponse({"detail": "Payload terlalu besar"}, status_code=413)
    try:
        res = await call_next(request)
        if request.method == "OPTIONS":
            res.headers["Access-Control-Allow-Private-Network"] = "true"
        return res
    except Exception as exc:  # noqa: BLE001
        log.exception("Unhandled error on %s %s", request.method, request.url.path)
        return JSONResponse(
            {"detail": f"Kesalahan server ({exc.__class__.__name__}): {redact_secrets(str(exc))}"},
            status_code=500,
        )


@app.on_event("startup")
def startup():
    db.init()
    styles.seed()
    pipeline.start_worker()
    # Quote Video & Social Publisher memakai engine Rust (src-tauri).
    # Worker Python duplikat hanya dinyalakan jika env ARYOCLIP_LEGACY_WORKERS=1.
    if os.environ.get("ARYOCLIP_LEGACY_WORKERS") == "1":
        from quote_video import niches as qv_niches, renderer as qv_renderer, templates as qv_templates  # noqa: PLC0415
        qv_niches.seed_niches()
        qv_templates.seed_templates()
        qv_renderer.start_worker()
        from autoclipper import clip_editor as ac_editor, publishing as ac_pub, queue as ac_queue  # noqa: PLC0415
        ac_editor.seed_clip_templates()
        ac_pub.start_publish_worker()
        ac_queue.start_autoclipper_worker()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, required=True)
    args = ap.parse_args()
    import uvicorn
    uvicorn.run(app, host="127.0.0.1", port=args.port, log_level="warning")


if __name__ == "__main__":
    main()
