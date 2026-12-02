"""Tests for v1.7.0 features: YouTube Analytics, Studio Audio Denoise, and Channel Watchlist."""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-v17-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import render  # noqa: E402
import server  # noqa: E402
import styles  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from routers import watchlist, youtube  # noqa: E402


def _make_av_video(out_mp4: Path):
    cmd = [
        str(config.FFMPEG),
        "-y",
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=3",
        "-f", "lavfi", "-i", "sine=frequency=440:duration=3",
        "-c:v", "libx264", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-shortest",
        str(out_mp4),
    ]
    subprocess.run(cmd, check=True, capture_output=True)


def test_v17_features():
    config.DATA = DATA_DIR
    db.init()
    styles.seed()
    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    # 1. YouTube Analytics
    youtube._save_creds(
        {
            "client_id": "cid",
            "client_secret": "csec",
            "refresh_token": "rt",
            "access_token": "at",
            "expires_at": time.time() + 3600,
        }
    )
    now = db.now()
    db.conn().execute(
        """INSERT INTO youtube_uploads (id, clip_id, video_id, url, title, privacy_status, status, created_at)
           VALUES (?,?,?,?,?,?,?,?)""",
        (db.new_id(), None, "YT_VID_1", "https://youtu.be/YT_VID_1", "Klip 1", "public", "done", now),
    )
    db.conn().commit()

    orig_stats = youtube._fetch_video_stats
    youtube._fetch_video_stats = lambda ids, tok: [
        {
            "id": "YT_VID_1",
            "snippet": {"title": "Klip 1"},
            "statistics": {"viewCount": "1250", "likeCount": "95", "commentCount": "12"},
        }
    ]
    try:
        r_an = client.get("/youtube/analytics", headers=h)
        assert r_an.status_code == 200
        d = r_an.json()
        assert d["connected"] is True and d["total_views"] == 1250 and d["total_likes"] == 95
    finally:
        youtube._fetch_video_stats = orig_stats
    print("[OK] YouTube Analytics endpoint")

    # 2. Studio Audio Denoise render
    src = DATA_DIR / "sample_av.mp4"
    _make_av_video(src)
    r_set = client.put("/settings", json={"audio_denoise": True, "audio_normalize": True}, headers=h)
    assert r_set.status_code == 200
    clip = {
        "id": db.new_id(),
        "start_s": 0.0,
        "end_s": 2.5,
        "format": "landscape",
        "subtitle_on": 0,
        "title_overlay": 0,
        "hook_title": "Test Denoise",
        "resolution": "720p",
    }
    from proc import Job
    work_dir = DATA_DIR / "work"
    work_dir.mkdir(exist_ok=True)
    out_mp4 = DATA_DIR / "denoised.mp4"
    render.render_clip(src, 640, 360, clip, [], out_mp4, work_dir, Job(), style=styles.get(styles.DEFAULT_ID))
    assert out_mp4.is_file() and out_mp4.stat().st_size > 10000
    print("[OK] Studio Audio Denoise (highpass + afftdn + loudnorm) render")

    # 3. Channel Watchlist
    r_add = client.post(
        "/watchlist",
        json={"name": "Aryo Channel", "channel_url": "https://www.youtube.com/@aryocoding", "min_duration_s": 300},
        headers=h,
    )
    assert r_add.status_code == 200
    wid = r_add.json()["channel"]["id"]

    orig_ch = watchlist._extract_channel_recent
    watchlist._extract_channel_recent = lambda url, max_items=5: [
        {"id": "short1", "title": "Short", "duration": 45},
        {"id": "long1", "title": "Podcast Baru", "duration": 1200},
    ]
    try:
        r_chk = client.post("/watchlist/check", headers=h)
        assert r_chk.status_code == 200
        chk = r_chk.json()
        assert chk["checked"] == 1
        assert len(chk["queued_urls"]) == 1 and "long1" in chk["queued_urls"][0]
        assert len(chk["queued_sessions"]) == 1
    finally:
        watchlist._extract_channel_recent = orig_ch

    r_del = client.delete(f"/watchlist/{wid}", headers=h)
    assert r_del.status_code == 200
    print("[OK] Channel Watchlist CRUD + auto-queue check")


if __name__ == "__main__":
    test_v17_features()
    db.close_all()
    print("SEMUA TEST V1.7.0 LULUS.")
