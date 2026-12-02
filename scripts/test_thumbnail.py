"""Tests for FFmpeg Auto Thumbnail Generator & YouTube thumbnail attachment."""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("ARYOCLIP_ENGINE", str(ROOT / "engine"))
sys.path.insert(0, str(ROOT / "backend"))
DATA_DIR = Path(tempfile.mkdtemp(prefix="aryoclip-thumb-"))
os.environ["ARYOCLIP_DATA"] = str(DATA_DIR)

import config  # noqa: E402
import db  # noqa: E402
import server  # noqa: E402
import thumbnail  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from routers import youtube  # noqa: E402


def _make_sample_video(out_mp4: Path):
    cmd = [
        str(config.FFMPEG),
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=25:duration=2",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        str(out_mp4),
    ]
    subprocess.run(cmd, check=True, capture_output=True)


def test_thumbnail_and_youtube_attach():
    config.DATA = DATA_DIR
    db.init()

    sample = DATA_DIR / "sample.mp4"
    _make_sample_video(sample)

    out_169 = DATA_DIR / "t169.jpg"
    thumbnail.generate_clip_thumbnail(sample, out_169, timestamp_s=0.5, text="RAHASIA AI VIRAL 2026", aspect="16:9")
    assert out_169.is_file() and out_169.read_bytes()[:3] == b"\xff\xd8\xff"

    out_916 = DATA_DIR / "t916.jpg"
    thumbnail.generate_clip_thumbnail(sample, out_916, timestamp_s=0.5, text="SHORT VIRAL", aspect="9:16")
    assert out_916.is_file() and out_916.read_bytes()[:3] == b"\xff\xd8\xff"

    sid = db.new_id()
    cid = db.new_id()
    now = db.now()
    conn = db.conn()
    conn.execute(
        """INSERT INTO sessions (id, source_type, source_path, title, duration_s, provider, model, transcribe_mode, output_dir, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?)""",
        (sid, "file", str(sample), "Sesi Thumb", 2.0, "groq", "llama-3.3-70b-versatile", "offline", str(DATA_DIR), now, now),
    )
    conn.execute(
        """INSERT INTO clips (id, session_id, rank, start_s, end_s, score_total, score_hook, score_flow, score_value, hook_title, social_caption, format, status, output_path, created_at, updated_at)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (cid, sid, 1, 0.0, 2.0, 95, 95, 95, 95, "Momen Viral", "Caption #ai", "face916", "done", str(sample), now, now),
    )
    conn.commit()

    client = TestClient(server.app)
    h = {"X-AryoClip-Token": server.TOKEN}

    r_gen = client.post(
        f"/clips/{cid}/thumbnail",
        json={"text": "HOOK KEREN", "with_text": True, "aspect": "16:9"},
        headers=h,
    )
    assert r_gen.status_code == 200
    assert Path(r_gen.json()["thumb_path"]).is_file()

    youtube._save_creds(
        {
            "client_id": "cid",
            "client_secret": "csec",
            "refresh_token": "rt",
            "access_token": "at",
            "expires_at": time.time() + 3600,
        }
    )
    orig_up = youtube._upload_video_file
    orig_thumb = youtube._upload_thumbnail
    called = {"thumb": False}

    youtube._upload_video_file = lambda *a, **kw: {"id": "VID_THUMB_OK"}
    youtube._upload_thumbnail = lambda vid, tp, tok: called.__setitem__("thumb", vid == "VID_THUMB_OK" and tp.is_file())
    try:
        r_up = client.post(
            "/youtube/upload",
            json={"clip_id": cid, "privacy_status": "private", "upload_thumbnail": True},
            headers=h,
        )
        assert r_up.status_code == 200
        assert r_up.json()["thumbnail_set"] is True
        assert called["thumb"] is True
    finally:
        youtube._upload_video_file = orig_up
        youtube._upload_thumbnail = orig_thumb

    print("[OK] FFmpeg thumbnail 16:9 & 9:16 + /clips/{id}/thumbnail + YT auto-attach")


if __name__ == "__main__":
    test_thumbnail_and_youtube_attach()
    db.close_all()
    print("SEMUA TEST THUMBNAIL LULUS.")
